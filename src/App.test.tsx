import "./test/setupTauri";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";
import { App } from "./App";
import { commands, emitSession, invoke, sendSession, settings } from "./test/tauriMock";

it("shows the two actions and honest availability on the home screen", async () => {
  render(<App />);
  expect(await screen.findByRole("button", { name: /^SEND/ })).toBeTruthy();
  expect(screen.getByRole("button", { name: /^RECEIVE/ })).toBeTruthy();
  expect(await screen.findByText("Bluetooth is off.")).toBeTruthy();
  expect(screen.getByText("Desk is ready. Connection: Local network")).toBeTruthy();
  expect(screen.getByText("Version 1.1.0")).toBeTruthy();
});

it("restores an active session and stays on it without other navigation", async () => {
  commands.get_session = () => sendSession({});
  render(<App />);
  expect(await screen.findByText("482 913")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Settings" })).toBeNull();

  act(() => emitSession(sendSession({ phase: "cancelled" })));
  commands.end_session = () => undefined;
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(await screen.findByRole("button", { name: /^SEND/ })).toBeTruthy();
});

it("saves a setting at once and reports a refused one", async () => {
  commands.update_settings = ({ settings: next }) => next;
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  fireEvent.click(screen.getByLabelText("Dark"));
  await waitFor(() => expect(document.documentElement.dataset.theme).toBe("dark"));
  expect(invoke).toHaveBeenCalledWith("update_settings", {
    settings: { ...settings, theme: "dark" },
  });

  const size = screen.getByLabelText<HTMLInputElement>("Maximum transfer size in MB");
  fireEvent.change(size, { target: { value: "20481" } });
  fireEvent.blur(size);
  expect(await screen.findByText("Enter a whole number from 1 to 20480.")).toBeTruthy();

  commands.update_settings = () => {
    throw { code: "permissionDenied", message: "The settings file is read-only." };
  };
  fireEvent.click(screen.getByRole("switch", { name: "Save history" }));
  expect((await screen.findByRole("alert")).textContent).toContain("read-only");
  expect(screen.getByRole("switch", { name: "Save history" }).getAttribute("aria-checked")).toBe("true");
});

it("lists history and clears it only after confirmation", async () => {
  commands.list_history = () => [
    {
      id: 1, name: "report.pdf", fileCount: 1, direction: "sent", size: 2048,
      deviceName: "Studio Mac", status: "completed", timestamp: 1_760_000_000_000,
    },
  ];
  commands.clear_history = () => undefined;
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "History" }));
  expect(await screen.findByText("report.pdf")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Clear history" }));
  expect(invoke).not.toHaveBeenCalledWith("clear_history");
  const dialog = screen.getByRole("alertdialog");
  fireEvent.click(dialog.querySelector<HTMLButtonElement>(".btn-danger")!);
  expect(await screen.findByText("No transfers yet")).toBeTruthy();
});
