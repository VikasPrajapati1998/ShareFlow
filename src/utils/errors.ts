import type { AppError } from "../types";

/** Turns anything thrown by a command into an error that can be shown. */
export function toAppError(cause: unknown): AppError {
  if (typeof cause === "object" && cause !== null && "code" in cause && "message" in cause) {
    return cause as AppError;
  }
  const message = cause instanceof Error ? cause.message : String(cause);
  return { code: "internal", message: `Something went wrong: ${message}` };
}
