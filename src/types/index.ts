/**
 * The contract between the Rust backend and the interface.
 * Every type here mirrors a serde type in `src-tauri/src` (camelCase fields).
 */

export type TransportKind = "lan" | "wifiDirect" | "bluetooth";
export type TransportPreference = "auto" | TransportKind;
export type ThemePreference = "system" | "light" | "dark";
export type OperatingSystem = "windows" | "linux" | "macos" | "unknown";

export interface TransportStatus {
  kind: TransportKind;
  available: boolean;
  /** True when the adapter exists but has not been proven between two physical devices. */
  /** Plain-language explanation, always present. */
  detail: string;
}

export interface AppInfo {
  version: string;
  deviceName: string;
  os: OperatingSystem;
  /** Hard limit in bytes (20 GB). */
  hardMaxBytes: number;
}

export interface AppError {
  code: ErrorCode;
  /** Message that can be shown to the user as it is. */
  message: string;
}

export type ErrorCode =
  | "invalidCode"
  | "codeExpired"
  | "tooManyAttempts"
  | "senderNotFound"
  | "receiverNotFound"
  | "connectionRefused"
  | "networkUnavailable"
  | "bluetoothUnavailable"
  | "unsupportedTransport"
  | "transferTooLarge"
  | "insufficientDiskSpace"
  | "permissionDenied"
  | "checksumMismatch"
  | "cancelled"
  | "declined"
  | "interrupted"
  | "destinationExists"
  | "fileChanged"
  | "notFound"
  | "invalidInput"
  | "protocol"
  | "busy"
  | "internal";

export type ItemKind = "file" | "folder";

export interface SelectedItem {
  /** Absolute path on this computer; also the item's identity. */
  path: string;
  name: string;
  kind: ItemKind;
  /** MIME type for files, null for folders or unknown types. */
  mime: string | null;
  size: number;
  /** Number of files inside (1 for a single file). */
  fileCount: number;
}

export interface InspectResult {
  items: SelectedItem[];
  /** Paths that were left out, with the reason. */
  skipped: { path: string; reason: string }[];
}

export type SendPhase =
  | "preparing" // reading files and computing checksums (progress is set)
  | "waiting" // code shown, waiting for a receiver
  | "codeExpired" // code expired or locked after failed attempts (error is set); offer a new code
  | "confirming" // receiver paired; the sender must confirm
  | "awaitingApproval" // sender confirmed; receiver is reviewing
  | "transferring"
  | "reconnecting" // connection lost; waiting for the receiver to resume
  | "verifying"
  | "completed"
  | "failed"
  | "cancelled";

export type ReceivePhase =
  | "searching"
  | "choosing" // several senders found (candidates is set)
  | "connecting"
  | "awaitingSender" // paired; the sender must confirm
  | "reviewing" // offer is set; user must approve or decline
  | "transferring"
  | "reconnecting"
  | "verifying"
  | "completed"
  | "failed"
  | "cancelled";

export interface PeerInfo {
  name: string;
  os: OperatingSystem;
  transport: TransportKind;
  /** Short code derived from the encrypted session, e.g. "48 21"; both screens must match. */
  verification: string;
}

export interface Candidate {
  id: string;
  name: string;
  os: OperatingSystem;
  transport: TransportKind;
}

export interface OfferEntry {
  id: number;
  /** File name only, made safe for display. */
  name: string;
  /** Safe relative path with "/" separators. */
  path: string;
  size: number;
  mime: string | null;
  kind: "file" | "text";
  /** First characters of a text item; null for files. */
  textPreview: string | null;
}

export interface Offer {
  entries: OfferEntry[];
  fileCount: number;
  textCount: number;
  totalBytes: number;
}

export interface Progress {
  /** Name of the file being processed. */
  currentFile: string | null;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  /** Smoothed. */
  bytesPerSecond: number;
  /** null until it can be estimated. */
  secondsRemaining: number | null;
}

export interface TransferResult {
  /** Receiver only: the folder files were saved in; null when only text was received. */
  destination: string | null;
  filesTransferred: number;
  filesSkipped: number;
  textsTransferred: number;
  bytesTransferred: number;
}

interface SessionBase {
  id: string;
  peer: PeerInfo | null;
  progress: Progress | null;
  error: AppError | null;
  result: TransferResult | null;
  /** Informational lines, e.g. "Bluetooth is off, using local network." */
  notices: string[];
}

export interface SendSession extends SessionBase {
  role: "send";
  phase: SendPhase;
  code: string | null;
  /** Unix time in milliseconds. */
  codeExpiresAt: number | null;
  /** Addresses ("192.168.1.5:50123") a receiver can enter by hand. */
  addresses: string[];
  transports: TransportKind[];
  totalBytes: number;
  fileCount: number;
}

export interface ReceiveSession extends SessionBase {
  role: "receive";
  phase: ReceivePhase;
  candidates: Candidate[];
  offer: Offer | null;
}

export type Session = SendSession | ReceiveSession;

export type ConflictAction = "rename" | "skip" | "replace";

export interface DestinationCheck {
  conflicts: { id: number; path: string }[];
  requiredBytes: number;
  freeBytes: number;
  enoughSpace: boolean;
}

export interface AcceptRequest {
  destination: string;
  /** Applied to conflicts without an override; never "replace" without explicit confirmation. */
  defaultAction: ConflictAction;
  overrides: Record<number, ConflictAction>;
}

export interface ReceivedText {
  id: number;
  name: string;
  /** Possibly shortened for display; copy and save always use the full text. */
  text: string;
  truncated: boolean;
  size: number;
}

export type HistoryStatus = "completed" | "failed" | "cancelled" | "declined";

export interface HistoryEntry {
  id: number;
  /** e.g. "report.pdf" or "report.pdf and 3 more". */
  name: string;
  fileCount: number;
  direction: "sent" | "received";
  size: number;
  deviceName: string;
  status: HistoryStatus;
  /** Unix time in milliseconds. */
  timestamp: number;
}

export interface Settings {
  deviceName: string;
  downloadDir: string;
  /** 1 to 20,480. */
  maxTransferMb: number;
  /** 60 to 1800. */
  codeExpirySeconds: number;
  theme: ThemePreference;
  preferredTransport: TransportPreference;
  autoDiscovery: boolean;
  notifications: boolean;
  saveHistory: boolean;
}
