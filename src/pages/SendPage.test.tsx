import "../test/setupTauri";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { appInfo, commands, invoke, open, peer, progress, sendSession, settings } from "../test/tauriMock";
import type { SendSession } from "../types";
import { MEGABYTE } from "../utils/format";
import { SendPage } from "./SendPage";

function page(session: SendSession | null, maxTransferMb = 20_480) {
  return (
    <SendPage
      session={session}
      settings={{ ...settings, maxTransferMb }}
      appInfo={appInfo}
      onStarted={vi.fn()}
      onEnd={vi.fn(async () => undefined)}
      onHome={vi.fn()}
    />
  );
}

const file = (name: string, size: number) => ({
  path: `C:\\${name}`, name, kind: "file", mime: null, size, fileCount: 1,
});
const shareButton = () => screen.getByRole<HTMLButtonElement>("button", { name: "Get share code" });

describe("selection", () => {
  it("blocks sending above the limit until an item is removed", async () => {
    open.mockResolvedValue(["C:\\big.zip", "C:\\small.txt"]);
    commands.inspect_paths = () => ({
      items: [file("big.zip", 10 * MEGABYTE), file("small.txt", 1)],
      skipped: [{ path: "C:\\link", reason: "Links are not followed." }],
    });
    commands.start_send = () => sendSession({ phase: "preparing" });
    render(page(null, 10));
    expect(shareButton().disabled).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: "Choose files" }));
    await screen.findByText("small.txt");
    expect(screen.getByRole("alert").textContent).toContain("1 byte over the 10 MB limit");
    expect(screen.getByText("Links are not followed.")).toBeTruthy();
    expect(shareButton().disabled).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: "Remove small.txt" }));
    expect(screen.queryByText("small.txt")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("10 MB of 10 MB")).toBeTruthy();
    expect(shareButton().disabled).toBe(false);

    fireEvent.click(shareButton());
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("start_send", { paths: ["C:\\big.zip"], texts: [] }),
    );
  });

  it("adds typed text to the selection", () => {
    render(page(null));
    fireEvent.click(screen.getByRole("button", { name: "Add text" }));
    fireEvent.change(screen.getByLabelText("Text to send"), { target: { value: "hello" } });
    fireEvent.submit(screen.getByLabelText("Text to send"));
    expect(screen.getByText("hello")).toBeTruthy();
    expect(screen.getByText("5 bytes of 20 GB")).toBeTruthy();
  });
});

describe("phases", () => {
  it.each<[Partial<SendSession>, string[]]>([
    [{ phase: "preparing", progress }, ["Preparing your files", "45%", "film.mp4", "Cancel"]],
    [{ phase: "waiting" }, ["SHARE CODE", "482 913", "Waiting for receiver…", "192.168.1.5:50123"]],
    [
      { phase: "codeExpired", error: { code: "codeExpired", message: "The code expired." } },
      ["The code expired.", "New code"],
    ],
    [{ phase: "confirming", peer }, ["Studio Mac", "macOS · Local network", "48 21", "Decline"]],
    [{ phase: "awaitingApproval", peer }, ["Waiting for approval", "Cancel"]],
    [{ phase: "transferring", progress }, ["5 MB/s", "11 s", "1 of 3", "45 MB of 100 MB"]],
    [{ phase: "reconnecting", progress }, ["Connection lost", "Cancel"]],
    [{ phase: "verifying", progress }, ["Checking the files"]],
    [
      {
        phase: "completed",
        result: {
          destination: null, filesTransferred: 2, filesSkipped: 1, textsTransferred: 0,
          bytesTransferred: MEGABYTE,
        },
      },
      ["2 files, 1 MB", "1 file skipped", "Done"],
    ],
    [
      { phase: "failed", error: { code: "interrupted", message: "The receiver went away." } },
      ["The receiver went away.", "Try again"],
    ],
    [{ phase: "cancelled" }, ["Transfer cancelled", "Done"]],
  ])("shows %o", (changes, texts) => {
    render(page(sendSession(changes)));
    for (const text of texts) expect(screen.getByText(text)).toBeTruthy();
  });

  it("exposes progress to assistive technology", () => {
    render(page(sendSession({ phase: "transferring", progress })));
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("45");
  });
});
