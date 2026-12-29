import { useEffect, useState } from "react";
import { getTransports } from "../services/deviceService";
import type { AppError, TransportStatus } from "../types";
import { toAppError } from "../utils/errors";

const REFRESH_MS = 15_000;

/** Keeps the availability of connection methods current while the screen is open. */
export function useTransports(): { transports: TransportStatus[] | null; error: AppError | null } {
  const [transports, setTransports] = useState<TransportStatus[] | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const next = await getTransports();
        if (!active) return;
        setTransports(next);
        setError(null);
      } catch (cause) {
        if (active) setError(toAppError(cause));
      }
    };
    void refresh();
    const timer = window.setInterval(refresh, REFRESH_MS);
    window.addEventListener("online", refresh);
    window.addEventListener("offline", refresh);
    return () => {
      active = false;
      window.clearInterval(timer);
      window.removeEventListener("online", refresh);
      window.removeEventListener("offline", refresh);
    };
  }, []);

  return { transports, error };
}
