import { CircleCheck, CircleX, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import type { Session } from "../types";
import { describeContents, formatBytes, plural } from "../utils/format";

const ICONS = {
  completed: { Icon: CircleCheck, color: "text-ok" },
  failed: { Icon: TriangleAlert, color: "text-danger" },
  cancelled: { Icon: CircleX, color: "text-muted" },
};

interface SessionOutcomeProps {
  session: Session;
  phase: keyof typeof ICONS;
  /** Buttons for what to do next. */
  children: ReactNode;
}

/** How a finished session ended, using only what the backend reported. */
export function SessionOutcome({ session, phase, children }: SessionOutcomeProps) {
  const { Icon, color } = ICONS[phase];
  const { result, error, peer } = session;
  return (
    <div className="card flex flex-col items-center gap-4 py-8 text-center">
      <Icon size={52} strokeWidth={1.5} className={color} aria-hidden="true" />
      {phase === "completed" && result && (
        <div>
          <p className="text-lg font-semibold">
            {describeContents(result.filesTransferred, result.textsTransferred)},{" "}
            {formatBytes(result.bytesTransferred)}
          </p>
          {peer && (
            <p className="text-muted">
              {session.role === "send" ? "Sent to" : "Received from"} {peer.name}
            </p>
          )}
          {result.filesSkipped > 0 && (
            <p className="text-muted">{plural(result.filesSkipped, "file")} skipped</p>
          )}
          {result.destination && (
            <p className="mt-2 text-sm break-all text-muted select-text">
              Saved in {result.destination}
            </p>
          )}
        </div>
      )}
      {phase !== "completed" && error && <p className="max-w-md">{error.message}</p>}
      <div className="flex flex-wrap justify-center gap-2">{children}</div>
    </div>
  );
}
