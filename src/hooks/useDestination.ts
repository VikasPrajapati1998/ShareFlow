import { useCallback, useEffect, useState } from "react";
import { checkDestination } from "../services/transferService";
import type { AppError, ConflictAction, DestinationCheck } from "../types";
import { toAppError } from "../utils/errors";

const NO_CONFLICTS: DestinationCheck["conflicts"] = [];

/** The chosen folder, its latest check and the decisions about existing files. */
export interface DestinationState {
  destination: string;
  setDestination: (folder: string) => void;
  /** Null until the current folder has been checked. */
  check: DestinationCheck | null;
  checking: boolean;
  error: AppError | null;
  recheck: () => void;
  conflicts: DestinationCheck["conflicts"];
  defaultAction: ConflictAction;
  actionFor: (id: number) => ConflictAction;
  setAction: (id: number, action: ConflictAction) => void;
  setAllActions: (action: ConflictAction) => void;
}

/** Checks the folder when it is opened and after every change. */
export function useDestination(initial: string, enabled: boolean): DestinationState {
  const [destination, setFolder] = useState(initial);
  const [attempt, setAttempt] = useState(0);
  const [check, setCheck] = useState<DestinationCheck | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [defaultAction, setDefaultAction] = useState<ConflictAction>("rename");
  const [overrides, setOverrides] = useState<Record<number, ConflictAction>>({});

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    setCheck(null);
    setError(null);
    checkDestination(destination).then(
      (result) => active && setCheck(result),
      (cause) => active && setError(toAppError(cause)),
    );
    return () => {
      active = false;
    };
  }, [destination, attempt, enabled]);

  const setAllActions = useCallback((action: ConflictAction) => {
    setDefaultAction(action);
    setOverrides({});
  }, []);

  const setDestination = useCallback(
    (folder: string) => {
      setFolder(folder);
      // Decisions belong to the files in the previous folder.
      setAllActions("rename");
      setAttempt((count) => count + 1);
    },
    [setAllActions],
  );

  return {
    destination,
    setDestination,
    check,
    checking: enabled && !check && !error,
    error,
    recheck: () => setAttempt((count) => count + 1),
    conflicts: check?.conflicts ?? NO_CONFLICTS,
    defaultAction,
    actionFor: (id) => overrides[id] ?? defaultAction,
    setAction: (id, action) => setOverrides((current) => ({ ...current, [id]: action })),
    setAllActions,
  };
}
