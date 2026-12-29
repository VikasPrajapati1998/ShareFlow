import { useCallback, useEffect, useState } from "react";
import * as transfer from "../services/transferService";
import type { AppError, Session } from "../types";
import { toAppError } from "../utils/errors";

/** The backend session as last reported, and the ways to change it. */
export interface SessionState {
  session: Session | null;
  loaded: boolean;
  error: AppError | null;
  /** Shows a session returned by a start command, unless a newer snapshot already arrived. */
  adopt: (started: Session) => void;
  /** Dismisses the finished session. */
  end: () => Promise<void>;
}

/** Follows the session owned by the backend, including one that was active before a reload. */
export function useSession(): SessionState {
  const [session, setSession] = useState<Session | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let active = true;
    let updated = false;
    let unlisten: (() => void) | undefined;

    const connect = async () => {
      try {
        const stop = await transfer.onSessionUpdate((next) => {
          if (!active) return;
          updated = true;
          setSession(next);
        });
        if (!active) return stop();
        unlisten = stop;
        const current = await transfer.getSession();
        // An event that arrived meanwhile is newer than this answer.
        if (active && !updated) setSession(current);
      } catch (cause) {
        if (active) setError(toAppError(cause));
      } finally {
        if (active) setLoaded(true);
      }
    };
    void connect();

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const adopt = useCallback((started: Session) => {
    setSession((current) => (current?.id === started.id ? current : started));
  }, []);

  const end = useCallback(async () => {
    await transfer.endSession();
    setSession(null);
  }, []);

  return { session, loaded, error, adopt, end };
}
