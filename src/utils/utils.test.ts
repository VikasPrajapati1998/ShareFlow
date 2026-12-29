import { describe, expect, it } from "vitest";
import { sanitizeCode } from "./code";
import { toAppError } from "./errors";
import { fileCategory, fileTypeLabel } from "./fileType";
import {
  describeContents,
  formatBytes,
  formatCountdown,
  formatDuration,
  formatSpeed,
  groupCode,
  MEGABYTE,
  percentOf,
} from "./format";
import { textSize } from "./selection";

describe("formatting", () => {
  it("formats sizes with 1024-based units", () => {
    expect(formatBytes(0)).toBe("0 bytes");
    expect(formatBytes(1)).toBe("1 byte");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(500 * MEGABYTE)).toBe("500 MB");
    expect(formatBytes(MEGABYTE - 1)).toBe("1 MB");
    expect(formatSpeed(2.5 * MEGABYTE)).toBe("2.5 MB/s");
  });

  it("formats durations and countdowns", () => {
    expect(formatDuration(4.2)).toBe("5 s");
    expect(formatDuration(125)).toBe("2 min 5 s");
    expect(formatDuration(3600)).toBe("1 h");
    expect(formatCountdown(245)).toBe("4:05");
    expect(formatCountdown(-3)).toBe("0:00");
  });

  it("never rounds unfinished progress up to 100", () => {
    expect(percentOf(999, 1000)).toBe(99);
    expect(percentOf(1000, 1000)).toBe(100);
    expect(percentOf(0, 0)).toBe(0);
  });

  it("describes contents and groups the code", () => {
    expect(describeContents(1, 2)).toBe("1 file and 2 texts");
    expect(groupCode("482913")).toBe("482 913");
  });
});

describe("sanitizeCode", () => {
  it("keeps six digits of typed or pasted input", () => {
    expect(sanitizeCode("482 913")).toBe("482913");
    expect(sanitizeCode(" 48-29-13-77\n")).toBe("482913");
    expect(sanitizeCode("abc")).toBe("");
    expect(sanitizeCode("４８２９１３")).toBe("482913");
  });
});

describe("file types", () => {
  it("recognises common groups", () => {
    expect(fileCategory("a.ZIP", "application/zip", "file")).toBe("archive");
    expect(fileCategory("a.jpg", "image/jpeg", "file")).toBe("image");
    expect(fileCategory("photos.zip", null, "folder")).toBe("folder");
    expect(fileTypeLabel("a.pdf", null, "file")).toBe("PDF");
    expect(fileTypeLabel("a.mp4", "video/mp4", "file")).toBe("Video, MP4");
    expect(fileTypeLabel("README", null, "file")).toBe("File");
  });
});

it("measures text in UTF-8 bytes", () => expect(textSize("né")).toBe(3));

it("keeps backend errors and wraps others", () => {
  const error = { code: "busy", message: "Busy." };
  expect(toAppError(error)).toBe(error);
  expect(toAppError(new Error("x")).code).toBe("internal");
});
