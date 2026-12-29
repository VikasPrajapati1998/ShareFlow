import type { AppInfo, SelectedItem, Settings } from "../types";
import { MEGABYTE } from "./format";

/** A piece of text that will be sent. */
export interface TextItem {
  id: number;
  text: string;
}

/** Size of a text in bytes when encoded as UTF-8. */
export function textSize(text: string): number {
  return new TextEncoder().encode(text).length;
}

/** The largest transfer allowed: the user's own limit, never above the fixed limit. */
export function transferLimit(settings: Settings, appInfo: AppInfo): number {
  return Math.min(settings.maxTransferMb * MEGABYTE, appInfo.hardMaxBytes);
}

/** Total size of everything selected. */
export function selectionSize(items: SelectedItem[], texts: TextItem[]): number {
  return (
    items.reduce((sum, item) => sum + item.size, 0) +
    texts.reduce((sum, item) => sum + textSize(item.text), 0)
  );
}
