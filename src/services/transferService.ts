import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AcceptRequest,
  DestinationCheck,
  InspectResult,
  ReceivedText,
  ReceiveSession,
  SendSession,
  Session,
} from "../types";

/** Calls `handler` with every session snapshot from the backend. */
export function onSessionUpdate(handler: (session: Session | null) => void): Promise<UnlistenFn> {
  return listen<Session | null>("session-update", (event) => handler(event.payload));
}

/** Reads the current session, for example after a reload. */
export const getSession = () => invoke<Session | null>("get_session");

/** Reads name, type and size of the given files and folders. */
export const inspectPaths = (paths: string[]) => invoke<InspectResult>("inspect_paths", { paths });

/** Starts sharing files and texts. */
export const startSend = (paths: string[], texts: string[]) =>
  invoke<SendSession>("start_send", { paths, texts });

/** Confirms or declines the receiver that entered the code. */
export const confirmSend = (accept: boolean) => invoke<void>("confirm_send", { accept });

/** Replaces an expired code. */
export const regenerateCode = () => invoke<void>("regenerate_code");

/** Looks for the sender that shows this code. */
export const startReceive = (code: string, address: string | null) =>
  invoke<ReceiveSession>("start_receive", { code, address });

/** Picks one of several senders. */
export const chooseSender = (id: string) => invoke<void>("choose_sender", { id });

/** Checks free space and name conflicts in a folder. */
export const checkDestination = (destination: string) =>
  invoke<DestinationCheck>("check_destination", { destination });

/** Approves the offered transfer. */
export const acceptTransfer = (request: AcceptRequest) =>
  invoke<void>("accept_transfer", { request });

/** Declines the offered transfer. */
export const rejectTransfer = () => invoke<void>("reject_transfer");

/** Aborts the active session. */
export const cancelSession = () => invoke<void>("cancel_session");

/** Dismisses a finished session. */
export const endSession = () => invoke<void>("end_session");

/** Reads the texts received in this session. */
export const readReceivedTexts = () => invoke<ReceivedText[]>("read_received_texts");

/** Copies a received text to the clipboard in full. */
export const copyReceivedText = (id: number) => invoke<void>("copy_received_text", { id });

/** Saves a received text to a file in full. */
export const saveReceivedText = (id: number, path: string) =>
  invoke<void>("save_received_text", { id, path });

/** Opens the folder of the finished transfer in the file manager. */
export const openReceivedFolder = () => invoke<void>("open_received_folder");

/** Lets the user pick files. Returns an empty list when dismissed. */
export async function pickFiles(): Promise<string[]> {
  return (await open({ multiple: true, title: "Choose files to send" })) ?? [];
}

/** Lets the user pick folders to send. Returns an empty list when dismissed. */
export async function pickFolders(): Promise<string[]> {
  return (await open({ directory: true, multiple: true, title: "Choose folders to send" })) ?? [];
}

/** Lets the user pick one folder to save in, or null when dismissed. */
export const pickDestination = (current: string) =>
  open({ directory: true, multiple: false, defaultPath: current, title: "Choose a folder" });

/** Lets the user pick where to save a text, or null when dismissed. */
export const pickTextFile = (name: string) =>
  save({ defaultPath: /\.txt$/i.test(name) ? name : `${name}.txt`, title: "Save text" });

/** Watches files dragged over the window and dropped on it. */
export function onFileDrop(
  onHover: (hovering: boolean) => void,
  onDrop: (paths: string[]) => void,
): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (payload.type === "enter") onHover(true);
    if (payload.type === "leave") onHover(false);
    if (payload.type === "drop") {
      onHover(false);
      onDrop(payload.paths);
    }
  });
}
