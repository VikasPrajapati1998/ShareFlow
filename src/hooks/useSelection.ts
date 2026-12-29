import { useCallback, useRef, useState } from "react";
import { inspectPaths } from "../services/transferService";
import type { AppError, InspectResult, SelectedItem } from "../types";
import { toAppError } from "../utils/errors";
import type { TextItem } from "../utils/selection";

/** Everything the user has chosen to send. */
export interface Selection {
  items: SelectedItem[];
  texts: TextItem[];
  skipped: InspectResult["skipped"];
  /** True while chosen paths are being read. */
  reading: boolean;
  readError: AppError | null;
  addPaths: (paths: string[]) => Promise<void>;
  addText: (text: string) => void;
  removeItem: (path: string) => void;
  removeText: (id: number) => void;
  clearSkipped: () => void;
  /** Empties the selection, for example after it was sent. */
  clear: () => void;
}

/** Holds the files, folders and texts to send. */
export function useSelection(): Selection {
  const [items, setItems] = useState<SelectedItem[]>([]);
  const [texts, setTexts] = useState<TextItem[]>([]);
  const [skipped, setSkipped] = useState<InspectResult["skipped"]>([]);
  const [pending, setPending] = useState(0);
  const [readError, setReadError] = useState<AppError | null>(null);
  const nextTextId = useRef(1);

  // Several drops may be read at once, so this counts them instead of refusing a second one.
  const addPaths = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return;
    setPending((count) => count + 1);
    setReadError(null);
    try {
      const result = await inspectPaths(paths);
      setSkipped(result.skipped);
      setItems((current) => {
        const known = new Map(current.map((item) => [item.path, item]));
        // A path chosen again replaces its entry, so its size is current.
        for (const item of result.items) known.set(item.path, item);
        return [...known.values()];
      });
    } catch (cause) {
      setReadError(toAppError(cause));
    } finally {
      setPending((count) => count - 1);
    }
  }, []);

  const addText = useCallback((text: string) => {
    const id = nextTextId.current++;
    setTexts((current) => [...current, { id, text }]);
  }, []);

  const removeItem = useCallback((path: string) => {
    setItems((current) => current.filter((item) => item.path !== path));
  }, []);

  const removeText = useCallback((id: number) => {
    setTexts((current) => current.filter((item) => item.id !== id));
  }, []);

  const clearSkipped = useCallback(() => setSkipped([]), []);

  const clear = useCallback(() => {
    setItems([]);
    setTexts([]);
    setSkipped([]);
  }, []);

  return {
    items,
    texts,
    skipped,
    reading: pending > 0,
    readError,
    addPaths,
    addText,
    removeItem,
    removeText,
    clearSkipped,
    clear,
  };
}
