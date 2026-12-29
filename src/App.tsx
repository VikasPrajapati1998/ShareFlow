import { useEffect, useState } from "react";
import { Header } from "./components/Header";
import { Message } from "./components/Message";
import { useSession } from "./hooks/useSession";
import { useSettings } from "./hooks/useSettings";
import { useTheme } from "./hooks/useTheme";
import { HistoryPage } from "./pages/HistoryPage";
import { Home } from "./pages/Home";
import { ReceivePage } from "./pages/ReceivePage";
import { SendPage } from "./pages/SendPage";
import { SettingsPage } from "./pages/SettingsPage";
import { getAppInfo } from "./services/deviceService";
import type { AppError, AppInfo, Session } from "./types";
import { toAppError } from "./utils/errors";
import { phaseTitle } from "./utils/phases";

type Page = "home" | "send" | "receive" | "history" | "settings";

/** What screen readers hear when the session moves on. */
function announcement(session: Session | null): string {
  if (!session) return "";
  const title = phaseTitle(session);
  return session.phase === "failed" && session.error ? `${title}. ${session.error.message}` : title;
}

/** Root of the interface. While a session exists, its page is always shown. */
export function App() {
  const { settings, error: settingsError, save } = useSettings();
  const { session, loaded, error: sessionError, adopt, end } = useSession();
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [infoError, setInfoError] = useState<AppError | null>(null);
  const [selected, setSelected] = useState<Page>("home");
  useTheme(settings?.theme ?? "system");

  useEffect(() => {
    getAppInfo().then(setAppInfo, (cause) => setInfoError(toAppError(cause)));
  }, []);

  // Stay on the page of a session after it ends, also when it was restored after a reload.
  const role = session?.role;
  useEffect(() => {
    if (role) setSelected(role);
  }, [role]);

  const page = role ?? selected;
  const goHome = () => setSelected("home");
  const loadError = settingsError ?? sessionError ?? infoError;

  if (loadError) {
    return (
      <main className="mx-auto max-w-md space-y-4 px-5 py-20">
        <Message tone="error">ShareFlow could not start. {loadError.message}</Message>
        <button type="button" className="btn btn-primary" onClick={() => window.location.reload()}>
          Try again
        </button>
      </main>
    );
  }
  if (!settings || !appInfo || !loaded) {
    return (
      <p role="status" className="py-20 text-center text-muted">
        Starting…
      </p>
    );
  }

  const accent = page === "send" || page === "receive" ? page : undefined;
  const width = page === "home" ? "max-w-4xl" : "max-w-2xl";
  return (
    <div data-accent={accent} className="flex min-h-full flex-col">
      <Header
        width={width}
        onOpen={page === "home" ? setSelected : undefined}
        onBack={page !== "home" && !session ? goHome : undefined}
      />
      <main className={`mx-auto flex w-full flex-1 flex-col px-5 pt-3 pb-6 ${width}`}>
        <p role="status" className="sr-only">
          {announcement(session)}
        </p>
        {page === "home" && (
          <Home
            appInfo={appInfo}
            deviceName={settings.deviceName}
            onSend={() => setSelected("send")}
            onReceive={() => setSelected("receive")}
          />
        )}
        {page === "send" && (
          <SendPage
            session={session?.role === "send" ? session : null}
            settings={settings}
            appInfo={appInfo}
            onStarted={adopt}
            onEnd={end}
            onHome={goHome}
          />
        )}
        {page === "receive" && (
          <ReceivePage
            session={session?.role === "receive" ? session : null}
            settings={settings}
            onStarted={adopt}
            onEnd={end}
            onHome={goHome}
          />
        )}
        {page === "history" && <HistoryPage saveHistory={settings.saveHistory} />}
        {page === "settings" && (
          <SettingsPage settings={settings} appInfo={appInfo} onSave={save} />
        )}
      </main>
    </div>
  );
}
