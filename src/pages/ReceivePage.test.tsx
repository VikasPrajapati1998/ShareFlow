import "../test/setupTauri";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { commands, invoke, offer, open, peer, progress, receiveSession, settings } from "../test/tauriMock";
import type { ReceiveSession } from "../types";
import { ReceivePage } from "./ReceivePage";

function page(session: ReceiveSession | null, autoDiscovery = true, onEnd = async () => undefined) {
  return (
    <ReceivePage
      session={session}
      settings={{ ...settings, autoDiscovery }}
      onStarted={vi.fn()}
      onEnd={onEnd}
      onHome={vi.fn()}
    />
  );
}

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const codeInput = () => screen.getByLabelText<HTMLInputElement>("Six-digit code");
const conflicts = [{ id: 1, path: "a.pdf" }, { id: 2, path: "docs/b.zip" }];
const space = { requiredBytes: 3072, freeBytes: 1024 ** 3, enoughSpace: true };
const review = () => receiveSession({ phase: "reviewing", peer, offer });

describe("code entry", () => {
  it("accepts pasted codes and connects", async () => {
    commands.start_receive = () => receiveSession({});
    render(page(null));
    expect(button("Connect").disabled).toBe(true);
    fireEvent.change(codeInput(), { target: { value: "482 913" } });
    expect(codeInput().value).toBe("482913");
    fireEvent.click(button("Connect"));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("start_receive", { code: "482913", address: null }),
    );
  });

  it("requires an address when discovery is off", () => {
    render(page(null, false));
    fireEvent.change(codeInput(), { target: { value: "482913" } });
    expect(button("Connect").disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Sender’s address"), { target: { value: "10.0.0.2:5000" } });
    expect(button("Connect").disabled).toBe(false);
  });

  it("returns to code entry after a wrong code and dismisses the failed session first", async () => {
    commands.start_receive = () => receiveSession({});
    const onEnd = vi.fn(async () => undefined);
    const error = { code: "invalidCode", message: "That code is not right." } as const;
    render(page(receiveSession({ phase: "failed", error }), true, onEnd));
    expect(screen.getByRole("alert").textContent).toBe("That code is not right.");
    fireEvent.change(codeInput(), { target: { value: "111111" } });
    fireEvent.click(button("Connect"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("start_receive", expect.anything()));
    expect(onEnd).toHaveBeenCalledOnce();
  });
});

describe("review", () => {
  it("asks before replacing and names how many files are replaced", async () => {
    commands.check_destination = () => ({ ...space, conflicts });
    commands.accept_transfer = () => undefined;
    render(page(review()));
    fireEvent.click(await screen.findByRole("button", { name: "Replace all" }));
    fireEvent.change(screen.getByLabelText("What to do with a.pdf"), { target: { value: "skip" } });
    fireEvent.click(button("Accept"));

    const dialog = screen.getByRole("alertdialog", { name: "Replace 1 file?" });
    expect(invoke).not.toHaveBeenCalledWith("accept_transfer", expect.anything());
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("accept_transfer", expect.anything());

    fireEvent.click(button("Accept"));
    fireEvent.click(button("Replace 1 file"));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("accept_transfer", {
        request: {
          destination: settings.downloadDir,
          defaultAction: "rename",
          overrides: { 1: "skip", 2: "replace" },
        },
      }),
    );
  });

  it("accepts without a dialog when nothing is replaced", async () => {
    commands.check_destination = () => ({ ...space, conflicts });
    commands.accept_transfer = () => undefined;
    render(page(review()));
    await screen.findByText("2 files already in this folder");
    fireEvent.click(button("Accept"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("accept_transfer", expect.anything()));
  });

  it("blocks accepting without space and checks a new folder", async () => {
    commands.check_destination = ({ destination }) => ({
      ...space,
      conflicts: [],
      enoughSpace: destination === "D:\\Big",
    });
    open.mockResolvedValue("D:\\Big");
    render(page(review()));
    expect((await screen.findByRole("alert")).textContent).toContain("not enough space");
    expect(button("Accept").disabled).toBe(true);
    fireEvent.click(button("Change"));
    await waitFor(() => expect(button("Accept").disabled).toBe(false));
    expect(screen.getByText("D:\\Big")).toBeTruthy();
  });

  it("shows text previews as plain text", () => {
    commands.check_destination = () => ({ ...space, conflicts: [] });
    render(page(review()));
    expect(screen.getByText("<b>not bold</b>")).toBeTruthy();
  });
});

describe("phases", () => {
  it.each<[Partial<ReceiveSession>, string[]]>([
    [{ phase: "searching" }, ["Looking for the sender", "Cancel"]],
    [
      { phase: "choosing", candidates: [{ id: "x", name: "Desk", os: "linux", transport: "lan" }] },
      ["Choose the sender", "Desk", "Connect"],
    ],
    [{ phase: "connecting" }, ["Connecting", "Cancel"]],
    [{ phase: "awaitingSender", peer }, ["Studio Mac", "48 21", "Cancel"]],
    [{ phase: "transferring", progress }, ["Receiving", "45%", "Cancel"]],
    [{ phase: "reconnecting", progress }, ["Connection lost", "Cancel"]],
    [{ phase: "verifying", progress }, ["Checking the files"]],
    [
      { phase: "failed", error: { code: "senderNotFound", message: "No sender found." } },
      ["No sender found.", "Enter a code again"],
    ],
    [{ phase: "cancelled" }, ["Transfer cancelled"]],
  ])("shows %o", (changes, texts) => {
    render(page(receiveSession(changes)));
    for (const text of texts) expect(screen.getByText(text)).toBeTruthy();
  });

  it("offers the folder and the received texts when completed", async () => {
    commands.read_received_texts = () => [
      { id: 3, name: "Note", text: "<i>hi</i>", truncated: false, size: 9 },
    ];
    commands.copy_received_text = () => undefined;
    commands.open_received_folder = () => undefined;
    const result = {
      destination: "C:\\Downloads", filesTransferred: 2, filesSkipped: 0, textsTransferred: 1,
      bytesTransferred: 3092,
    };
    render(page(receiveSession({ phase: "completed", peer, result })));
    expect(await screen.findByText("<i>hi</i>")).toBeTruthy();
    fireEvent.click(button("Copy"));
    await screen.findByText("Copied");
    expect(invoke).toHaveBeenCalledWith("copy_received_text", { id: 3 });
    fireEvent.click(button("Open folder"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("open_received_folder"));
  });
});
