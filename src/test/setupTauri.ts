import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import { invoke, listen, open, resetTauri, save } from "./tauriMock";

// Imported by each component test, so that only the Tauri modules are replaced.
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => undefined }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open, save }));

beforeEach(resetTauri);
afterEach(cleanup);
