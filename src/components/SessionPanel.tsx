import type { ReactNode } from "react";
import type { AppError, Session } from "../types";
import { phaseTitle } from "../utils/phases";
import { Heading } from "./Heading";
import { Message } from "./Message";

interface SessionPanelProps {
  session: Session;
  /** One sentence below the heading. */
  detail?: string;
  /** Failure of the user's last action, separate from the session's own error. */
  actionError: AppError | null;
  children?: ReactNode;
}

/** Common frame of every session screen: heading, notices and action errors. */
export function SessionPanel({ session, detail, actionError, children }: SessionPanelProps) {
  const title = phaseTitle(session);
  return (
    <div key={session.phase} className="enter space-y-4">
      <div>
        <Heading>{title}</Heading>
        {detail && <p className="mt-1 text-muted">{detail}</p>}
      </div>
      {session.notices.map((notice) => (
        <Message key={notice} tone="info">
          {notice}
        </Message>
      ))}
      {actionError && <Message tone="error">{actionError.message}</Message>}
      {children}
    </div>
  );
}
