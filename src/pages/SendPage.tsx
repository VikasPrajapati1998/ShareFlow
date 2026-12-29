import { DeviceCard } from "../components/DeviceCard";
import { FileSelector } from "../components/FileSelector";
import { Heading } from "../components/Heading";
import { Message } from "../components/Message";
import { PairingCode } from "../components/PairingCode";
import { SessionOutcome } from "../components/SessionOutcome";
import { SessionPanel } from "../components/SessionPanel";
import { TransferProgress } from "../components/TransferProgress";
import { useAction } from "../hooks/useAction";
import { useSelection } from "../hooks/useSelection";
import {
  cancelSession,
  confirmSend,
  regenerateCode,
  startSend,
} from "../services/transferService";
import type { AppInfo, SendPhase, SendSession, Session, Settings } from "../types";
import { formatBytes, plural, transportName } from "../utils/format";
import { phaseTitle } from "../utils/phases";
import { transferLimit } from "../utils/selection";

interface SendPageProps {
  session: SendSession | null;
  settings: Settings;
  appInfo: AppInfo;
  onStarted: (session: Session) => void;
  /** Dismisses the finished session. */
  onEnd: () => Promise<void>;
  onHome: () => void;
}

/** Everything the sender sees, from choosing files to the result. */
export function SendPage(props: SendPageProps) {
  const { session, settings, appInfo, onStarted, onEnd, onHome } = props;
  const selection = useSelection();
  const action = useAction();

  if (session) {
    return (
      <SendSessionView
        session={session}
        onEnd={async () => {
          await onEnd();
          if (session.phase === "completed") selection.clear();
        }}
        onHome={onHome}
      />
    );
  }

  const limit = transferLimit(settings, appInfo);
  const start = () =>
    action.run(async () => {
      const paths = selection.items.map((item) => item.path);
      const texts = selection.texts.map((item) => item.text);
      onStarted(await startSend(paths, texts));
    });

  return (
    <div className="enter space-y-4">
      <div>
        <Heading>Send</Heading>
        <p className="mt-1 text-muted">Choose what to send. Nothing leaves your local connection.</p>
      </div>
      {action.error && <Message tone="error">{action.error.message}</Message>}
      <FileSelector
        selection={selection}
        limit={limit}
        limitCanBeRaised={limit < appInfo.hardMaxBytes}
        sending={action.busy}
        onSend={() => void start()}
      />
    </div>
  );
}

const DETAILS: Partial<Record<SendPhase, string>> = {
  preparing: "ShareFlow reads each file so the receiver can check it later.",
  waiting: "Open ShareFlow on the other device, choose Receive and enter this code.",
  confirming: "This device entered your code.",
  awaitingApproval: "The receiver is looking at your files.",
  reconnecting: "Waiting for the receiver to come back. The transfer will continue by itself.",
  verifying: "The receiver is making sure that every file arrived unchanged.",
};

interface SendSessionViewProps {
  session: SendSession;
  onEnd: () => Promise<void>;
  onHome: () => void;
}

function SendSessionView({ session, onEnd, onHome }: SendSessionViewProps) {
  const { phase, peer } = session;
  const action = useAction(phase);

  const cancelButton = (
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
  );
  const finish = async (goHome: boolean) => {
    if ((await action.run(onEnd)) && goHome) onHome();
  };

  return (
    <SessionPanel session={session} detail={DETAILS[phase]} actionError={action.error}>
      {phase === "waiting" && (
        <>
          {session.code && <PairingCode code={session.code} expiresAt={session.codeExpiresAt} />}
          <p className="flex items-center justify-center gap-2.5 font-medium">
            <span className="pulse size-2 rounded-full bg-accent" aria-hidden="true" />
            Waiting for receiver…
          </p>
          <div className="card space-y-3 text-sm">
            <p>
              <span className="text-muted">Sharing </span>
              {session.fileCount > 0 && `${plural(session.fileCount, "item")}, `}
              {formatBytes(session.totalBytes)}
              {session.transports.length > 0 && (
                <>
                  <span className="text-muted"> over </span>
                  {session.transports.map(transportName).join(", ")}
                </>
              )}
            </p>
            {session.addresses.length > 0 && (
              <div>
                <p className="text-muted">
                  If the receiver can’t find this device, enter one of these addresses there:
                </p>
                <ul className="mt-1 font-semibold break-all tabular-nums select-text">
                  {session.addresses.map((address) => (
                    <li key={address}>{address}</li>
                  ))}
                </ul>
              </div>
            )}
          </div>
          {cancelButton}
        </>
      )}

      {phase === "codeExpired" && (
        <>
          {session.error && <Message tone="error">{session.error.message}</Message>}
          <p className="text-muted">Your files are still ready. Create a new code to continue.</p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              className="btn btn-secondary"
              disabled={action.busy}
              onClick={() => void action.run(cancelSession)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={action.busy}
              onClick={() => void action.run(regenerateCode)}
            >
              New code
            </button>
          </div>
        </>
      )}

      {phase === "confirming" && (
        <>
          {peer && <DeviceCard {...peer} />}
          <p className="text-muted">
            {session.fileCount > 0 && `${plural(session.fileCount, "item")}, `}
            {formatBytes(session.totalBytes)} in total
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              className="btn btn-secondary"
              disabled={action.busy}
              onClick={() => void action.run(() => confirmSend(false))}
            >
              Decline
            </button>
            <button
              type="button"
              className="btn btn-primary px-6"
              disabled={action.busy || !peer}
              onClick={() => void action.run(() => confirmSend(true))}
            >
              Send
            </button>
          </div>
        </>
      )}

      {phase === "awaitingApproval" && (
        <>
          {peer && <DeviceCard {...peer} />}
          {cancelButton}
        </>
      )}

      {(phase === "preparing" ||
        phase === "transferring" ||
        phase === "reconnecting" ||
        phase === "verifying") && (
        <>
          <TransferProgress
            progress={session.progress}
            label={phaseTitle(session)}
            moving={phase !== "reconnecting"}
          />
          {cancelButton}
        </>
      )}

      {(phase === "completed" || phase === "failed" || phase === "cancelled") && (
        <SessionOutcome session={session} phase={phase}>
          <button
            type="button"
            className="btn btn-secondary"
            disabled={action.busy}
            onClick={() => void finish(false)}
          >
            {phase === "completed" ? "Send more" : "Try again"}
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={action.busy}
            onClick={() => void finish(true)}
          >
            Done
          </button>
        </SessionOutcome>
      )}
    </SessionPanel>
  );
}
