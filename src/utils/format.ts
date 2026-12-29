import type { OperatingSystem, TransportKind } from "../types";

/** Bytes in one megabyte, as used for every limit in the app. */
export const MEGABYTE = 1024 * 1024;

const UNITS = ["KB", "MB", "GB", "TB"];

/** Formats a byte count, for example "1.5 MB". */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} ${bytes === 1 ? "byte" : "bytes"}`;
  let value = bytes / 1024;
  let unit = 0;
  // Compare the rounded value so that 1023.99 KB becomes "1 MB", not "1024 KB".
  while (Math.round(value * 10) / 10 >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${Math.round(value * 10) / 10} ${UNITS[unit]}`;
}

/** Formats a transfer speed, for example "12.4 MB/s". */
export function formatSpeed(bytesPerSecond: number): string {
  return `${formatBytes(Math.max(0, Math.round(bytesPerSecond)))}/s`;
}

/** Formats an estimated duration, for example "2 min 5 s". */
export function formatDuration(seconds: number): string {
  const total = Math.max(0, Math.ceil(seconds));
  if (total < 60) return `${total} s`;
  const minutes = Math.floor(total / 60);
  if (minutes < 60) return total % 60 ? `${minutes} min ${total % 60} s` : `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
}

/** Formats a countdown as minutes and seconds, for example "4:05". */
export function formatCountdown(seconds: number): string {
  const total = Math.max(0, seconds);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

/** Formats a Unix time in milliseconds as a local date and time. */
export function formatDateTime(timestamp: number): string {
  return new Date(timestamp).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

/** Whole percentage of `done` in `total`, rounded down so that 100 always means finished. */
export function percentOf(done: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(100, Math.max(0, Math.floor((done / total) * 100)));
}

/** Writes a count with its noun, for example "1 file" or "3 files". */
export function plural(count: number, noun: string): string {
  return `${count.toLocaleString()} ${noun}${count === 1 ? "" : "s"}`;
}

/** Describes a number of files and texts, for example "2 files and 1 text". */
export function describeContents(files: number, texts: number): string {
  const parts = [files > 0 && plural(files, "file"), texts > 0 && plural(texts, "text")];
  return parts.filter(Boolean).join(" and ") || "0 files";
}

/** Splits a six-digit code into two readable groups. */
export function groupCode(code: string): string {
  return code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code;
}

const OS_NAMES: Record<OperatingSystem, string> = {
  windows: "Windows",
  linux: "Linux",
  macos: "macOS",
  unknown: "Unknown system",
};

/** Display name of an operating system. */
export function osName(os: OperatingSystem): string {
  return OS_NAMES[os];
}

const TRANSPORT_NAMES: Record<TransportKind, string> = {
  lan: "Local network",
  wifiDirect: "Wi-Fi Direct",
  bluetooth: "Bluetooth",
};

/** Display name of a connection method. */
export function transportName(kind: TransportKind): string {
  return TRANSPORT_NAMES[kind];
}
