import { invoke } from "@tauri-apps/api/core";
import type { AppInfo, HistoryEntry, Settings, TransportStatus } from "../types";

/** Reads the app version and details of this device. */
export const getAppInfo = () => invoke<AppInfo>("app_info");

/** Reads which connection methods work on this device right now. */
export const getTransports = () => invoke<TransportStatus[]>("get_transports");

/** Reads the saved settings. */
export const getSettings = () => invoke<Settings>("get_settings");

/** Validates and saves the settings. Returns what was stored. */
export const updateSettings = (settings: Settings) =>
  invoke<Settings>("update_settings", { settings });

/** Reads past transfers. */
export const listHistory = () => invoke<HistoryEntry[]>("list_history");

/** Deletes the list of past transfers. */
export const clearHistory = () => invoke<void>("clear_history");
