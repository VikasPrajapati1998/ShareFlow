import { FolderOpen } from "lucide-react";
import { useState } from "react";
import { CodeEntry } from "../components/CodeEntry";
import { DeviceCard } from "../components/DeviceCard";
import { OfferReview } from "../components/OfferReview";
import { ReceivedTexts } from "../components/ReceivedTexts";
import { SessionOutcome } from "../components/SessionOutcome";
import { SessionPanel } from "../components/SessionPanel";
import { TransferProgress } from "../components/TransferProgress";
import { useAction } from "../hooks/useAction";
import {
  cancelSession,
  chooseSender,
  openReceivedFolder,
  startReceive,
} from "../services/transferService";
import type { ReceivePhase, ReceiveSession, Session, Settings } from "../types";
import { phaseTitle } from "../utils/phases";

interface ReceivePageProps {
  session: ReceiveSession | null;
  settings: Settings;
  onStarted: (session: Session) => void;
  /** Dismisses the finished session. */
  onEnd: () => Promise<void>;
  onHome: () => void;
}

/** Everything the receiver sees, from entering the code to the result. */
export function ReceivePage({ session, settings, onStarted, onEnd, onHome }: ReceivePageProps) {
  const action = useAction();
  const [suggestAddress, setSuggestAddress] = useState(false);

  // A wrong or expired code leads straight back to the code field, with the reason above it.
  const codeError =
    session?.phase === "failed" &&
    (session.error?.code === "invalidCode" || session.error?.code === "codeExpired")
      ? session.error
      : null;

  if (session && !codeError) {
    return (
      <ReceiveSessionView
        session={session}
        downloadDir={settings.downloadDir}
        onEnd={async () => {
          setSuggestAddress(session.error?.code === "senderNotFound");
          await onEnd();
        }}
        onHome={onHome}
      />
    );
  }

  const connect = (code: string, address: string | null) =>
    action.run(async () => {
      if (session) await onEnd();
      onStarted(await startReceive(code, address));
    });

  const leave = async () => {
    if (!session || (await action.run(onEnd))) onHome();
  };

  return (
    <CodeEntry
      autoDiscovery={settings.autoDiscovery}
      suggestAddress={suggestAddress}
      error={action.error ?? codeError}
      busy={action.busy}
      onConnect={(code, address) => void connect(code, address)}
      onCancel={() => void leave()}
    />
  );
}

const DETAILS: Partial<Record<ReceivePhase, string>> = {
  searching: "Keep ShareFlow open on the sending device.",
  choosing: "More than one device is sharing nearby. Choose the one that showed you the code.",
  connecting: "Setting up an encrypted connection.",
  awaitingSender: "The sender has to confirm your device first.",
  reviewing: "Accept only if you know the sender and expect these items.",
  reconnecting: "Trying to reach the sender again. The transfer will continue by itself.",
  verifying: "Making sure that every file arrived unchanged.",
};

interface ReceiveSessionViewProps {
  session: ReceiveSession;
  downloadDir: string;
  onEnd: () => Promise<void>;
  onHome: () => void;
}

function ReceiveSessionView(props: ReceiveSessionViewProps) {
  const { session, downloadDir, onEnd, onHome } = props;
  const { phase, peer, result } = session;
  const action = useAction(phase);
  const connecting =
    phase === "searching" ||
    phase === "choosing" ||
    phase === "connecting" ||
    phase === "awaitingSender";
  const moving = phase === "transferring" || phase === "reconnecting" || phase === "verifying";

  const finish = async () => {
    if (await action.run(onEnd)) onHome();
  };

  return (
    <SessionPanel session={session} detail={DETAILS[phase]} actionError={action.error}>
      {(phase === "searching" || phase === "connecting") && (
        <div className="card grid place-items-center py-14">
          <span className="pulse size-4 rounded-full bg-accent" aria-hidden="true" />
        </div>
      )}

      {phase === "choosing" && (
        <ul className="space-y-3">
          {session.candidates.map((candidate) => (
            <li key={candidate.id}>
              <DeviceCard name={candidate.name} os={candidate.os} transport={candidate.transport}>
                <button
                  type="button"
                  className="btn btn-primary"
                  aria-label={`Connect to ${candidate.name}`}
                  disabled={action.busy}
                  onClick={() => void action.run(() => chooseSender(candidate.id))}
                >
                  Connect
                </button>
              </DeviceCard>
            </li>
          ))}
        </ul>
      )}

      {(phase === "awaitingSender" || phase === "reviewing") && peer && <DeviceCard {...peer} />}

      {phase === "reviewing" && session.offer && (
        <OfferReview offer={session.offer} downloadDir={downloadDir} action={action} />
      )}

      {moving && (
        <TransferProgress
          progress={session.progress}
          label={phaseTitle(session)}
          moving={phase !== "reconnecting"}
        />
      )}

      {(connecting || moving) && (
        <div className="flex justify-end">
          <button
            type="button"
            className="btn btn-secondary"
            disabled={action.busy}
            onClick={() => void action.run(cancelSession)}
          >
            Cancel
          </button>
        </div>
      )}

      {(phase === "completed" || phase === "failed" || phase === "cancelled") && (
        <SessionOutcome session={session} phase={phase}>
          {phase !== "completed" && (
            <button
              type="button"
              className="btn btn-secondary"
              disabled={action.busy}
              onClick={() => void action.run(onEnd)}
            >
              Enter a code again
            </button>
          )}
          {phase === "completed" && result?.destination && (
            <button
              type="button"
              className="btn btn-secondary"
              disabled={action.busy}
              onClick={() => void action.run(openReceivedFolder)}
            >
              <FolderOpen size={18} aria-hidden="true" /> Open folder
            </button>
          )}
          <button
            type="button"
            className="btn btn-primary"
            disabled={action.busy}
            onClick={() => void finish()}
          >
            Done
          </button>
        </SessionOutcome>
      )}

      {phase === "completed" && result !== null && result.textsTransferred > 0 && <ReceivedTexts />}
    </SessionPanel>
  );
}
