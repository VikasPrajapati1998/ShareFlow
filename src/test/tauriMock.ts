import { vi } from "vitest";
import type { AppInfo, Offer, ReceiveSession, SendSession, Session, Settings } from "../types";
import { MEGABYTE } from "../utils/format";

type Handler = (args: Record<string, unknown>) => unknown;

/** Answers for backend commands; each test sets the ones it needs. */
export const commands: Record<string, Handler> = {};

/** Records every command with its arguments. */
export const invoke = vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
  const handler = commands[name];
  if (!handler) throw new Error(`Unexpected command ${name}`);
  return handler(args);
});

type SessionListener = (event: { payload: Session | null }) => void;
let sessionListener: SessionListener | undefined;

export const listen = vi.fn(async (_event: string, listener: SessionListener) => {
  sessionListener = listener;
  return () => {
    sessionListener = undefined;
  };
});

/** Sends a snapshot as the backend would. */
export function emitSession(session: Session | null): void {
  sessionListener?.({ payload: session });
}

export const open = vi.fn();
export const save = vi.fn();

export const appInfo: AppInfo = {
  version: "1.1.0",
  deviceName: "Desk",
  os: "windows",
  hardMaxBytes: 20_480 * MEGABYTE,
};

export const settings: Settings = {
  deviceName: "Desk",
  downloadDir: "C:\\Downloads",
  maxTransferMb: 20_480,
  codeExpirySeconds: 300,
  theme: "system",
  preferredTransport: "auto",
  autoDiscovery: true,
  notifications: true,
  saveHistory: true,
};

const base = { id: "s1", peer: null, progress: null, error: null, result: null, notices: [] };

export const peer = {
  name: "Studio Mac",
  os: "macos",
  transport: "lan",
  verification: "48 21",
} as const;

export const progress = {
  currentFile: "film.mp4",
  filesDone: 1,
  filesTotal: 3,
  bytesDone: 45 * MEGABYTE,
  bytesTotal: 100 * MEGABYTE,
  bytesPerSecond: 5 * MEGABYTE,
  secondsRemaining: 11,
};

export function sendSession(changes: Partial<SendSession>): SendSession {
  return {
    ...base,
    role: "send",
    phase: "waiting",
    code: "482913",
    codeExpiresAt: Date.now() + 120_000,
    addresses: ["192.168.1.5:50123"],
    transports: ["lan"],
    totalBytes: 3 * MEGABYTE,
    fileCount: 2,
    ...changes,
  };
}

export function receiveSession(changes: Partial<ReceiveSession>): ReceiveSession {
  return { ...base, role: "receive", phase: "searching", candidates: [], offer: null, ...changes };
}

export const offer: Offer = {
  entries: [
    { id: 1, name: "a.pdf", path: "a.pdf", size: 1024, mime: "application/pdf", kind: "file", textPreview: null },
    { id: 2, name: "b.zip", path: "docs/b.zip", size: 2048, mime: "application/zip", kind: "file", textPreview: null },
    { id: 3, name: "Note", path: "Note", size: 20, mime: "text/plain", kind: "text", textPreview: "<b>not bold</b>" },
  ],
  fileCount: 2,
  textCount: 1,
  totalBytes: 3092,
};

/** Restores default answers and adds the browser features jsdom lacks. */
export function resetTauri(): void {
  vi.clearAllMocks();
  sessionListener = undefined;
  for (const name of Object.keys(commands)) delete commands[name];
  Object.assign(commands, {
    app_info: () => appInfo,
    get_settings: () => settings,
    get_session: () => null,
    get_transports: () => [
      { kind: "lan", available: true, detail: "Connected." },
      { kind: "wifiDirect", available: false, detail: "No adapter." },
      { kind: "bluetooth", available: false, detail: "Bluetooth is off." },
    ],
  });
  window.matchMedia = vi.fn().mockReturnValue({
    matches: false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close() {
    this.removeAttribute("open");
  };
}
