import type { ReceivePhase, SendPhase, Session } from "../types";

const SEND_TITLES: Record<SendPhase, string> = {
  preparing: "Preparing your files",
  waiting: "Ready to share",
  codeExpired: "This code no longer works",
  confirming: "Send to this device?",
  awaitingApproval: "Waiting for approval",
  transferring: "Sending",
  reconnecting: "Connection lost",
  verifying: "Checking the files",
  completed: "Sent",
  failed: "The transfer failed",
  cancelled: "Transfer cancelled",
};

const RECEIVE_TITLES: Record<ReceivePhase, string> = {
  searching: "Looking for the sender",
  choosing: "Choose the sender",
  connecting: "Connecting",
  awaitingSender: "Waiting for the sender",
  reviewing: "Accept this transfer?",
  transferring: "Receiving",
  reconnecting: "Connection lost",
  verifying: "Checking the files",
  completed: "Received",
  failed: "The transfer failed",
  cancelled: "Transfer cancelled",
};

/** Heading for the current phase; also what screen readers announce. */
export function phaseTitle(session: Session): string {
  return session.role === "send" ? SEND_TITLES[session.phase] : RECEIVE_TITLES[session.phase];
}
