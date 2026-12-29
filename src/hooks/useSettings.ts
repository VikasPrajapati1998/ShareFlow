import { useCallback, useEffect, useRef, useState } from "react";
import { getSettings, updateSettings } from "../services/deviceService";
import type { AppError, Settings } from "../types";
import { toAppError } from "../utils/errors";

/** Saves some settings. Resolves to null, or to the reason it failed. */
export type SaveSettings = (patch: Partial<Settings>) => Promise<AppError | null>;

/** Loads the settings and saves changes one after another. */
export function useSettings(): {
  settings: Settings | null;
  error: AppError | null;
  save: SaveSettings;
} {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const latest = useRef<Settings | null>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());

  const store = useCallback((next: Settings) => {
    latest.current = next;
    setSettings(next);
  }, []);

  useEffect(() => {
    getSettings().then(store, (cause) => setError(toAppError(cause)));
  }, [store]);

  const save = useCallback<SaveSettings>(
    (patch) => {
      const result = queue.current.then(async () => {
        if (!latest.current) return null;
        try {
          store(await updateSettings({ ...latest.current, ...patch }));
          return null;
        } catch (cause) {
          return toAppError(cause);
        }
      });
      queue.current = result;
      return result;
    },
    [store],
  );

  return { settings, error, save };
}
