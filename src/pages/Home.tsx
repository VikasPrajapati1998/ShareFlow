import { Heading } from "../components/Heading";
import { Message } from "../components/Message";
import { ReceiveButton } from "../components/ReceiveButton";
import { SendButton } from "../components/SendButton";
import { TransportList } from "../components/TransportList";
import { useTransports } from "../hooks/useTransports";
import type { AppInfo, TransportStatus } from "../types";
import { transportName } from "../utils/format";

interface HomeProps {
  appInfo: AppInfo;
  deviceName: string;
  onSend: () => void;
  onReceive: () => void;
}

function connectionStatus(transports: TransportStatus[] | null, deviceName: string) {
  if (!transports) return { ready: false, text: "Checking your connection…" };
  // The local network is the main method; the others are named when only they work.
  const usable =
    transports.find(({ kind, available }) => kind === "lan" && available) ??
    transports.find(({ available }) => available);
  if (!usable) {
    return { ready: false, text: "Not connected. Join a Wi-Fi or wired network to share files." };
  }
  return { ready: true, text: `${deviceName} is ready. Connection: ${transportName(usable.kind)}` };
}

/** Start screen with the two main actions and the state of the connection methods. */
export function Home({ appInfo, deviceName, onSend, onReceive }: HomeProps) {
  const { transports, error } = useTransports();
  const status = connectionStatus(transports, deviceName);

  return (
    <div className="enter flex flex-1 flex-col gap-5">
      <div>
        <Heading>Share with a nearby computer</Heading>
        {!error && (
          <p role="status" className="mt-1 flex items-center gap-2 text-muted">
            <span
              className={`size-2 shrink-0 rounded-full ${status.ready ? "bg-ok" : "bg-control"}`}
              aria-hidden="true"
            />
            <span className="min-w-0 break-words">{status.text}</span>
          </p>
        )}
      </div>

      <div className="grid grid-cols-2 gap-4">
        <SendButton onClick={onSend} />
        <ReceiveButton onClick={onReceive} />
      </div>

      {error && (
        <Message tone="error">The connection methods could not be checked. {error.message}</Message>
      )}
      {transports && (
        <section aria-label="Connection methods">
          <TransportList transports={transports} />
        </section>
      )}

      <p className="mt-auto pt-2 text-center text-xs text-muted">Version {appInfo.version}</p>
    </div>
  );
}
