import { useCallback, useEffect, useRef, useState } from "react";
import type { AppError } from "../types";
import { toAppError } from "../utils/errors";

/** State of a user action that calls the backend. */
export interface Action {
  busy: boolean;
  error: AppError | null;
  /** Runs one task at a time. Resolves to true when it succeeded. */
  run: (task: () => Promise<unknown>) => Promise<boolean>;
}

/**
 * Tracks progress and failure of backend calls started by the user.
 * An error is dropped when `scope` changes, for example when the session moves on.
 */
export function useAction(scope?: string): Action {
  const running = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const run = useCallback(async (task: () => Promise<unknown>) => {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    setError(null);
    try {
      await task();
      return true;
    } catch (cause) {
      setError(toAppError(cause));
      return false;
    } finally {
      running.current = false;
      setBusy(false);
    }
  }, []);

  useEffect(() => setError(null), [scope]);

  return { busy, error, run };
}
