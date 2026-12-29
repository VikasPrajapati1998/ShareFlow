import type { ItemKind } from "../types";

/** Broad file groups, each with its own icon. */
export type FileCategory =
  | "folder"
  | "text"
  | "image"
  | "audio"
  | "video"
  | "pdf"
  | "archive"
  | "document"
  | "other";

const ARCHIVES = new Set(["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "zst", "iso", "cab"]);
const DOCUMENTS = new Set([
  "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp",
]);
const LABELS: Record<FileCategory, string> = {
  folder: "Folder",
  text: "Text",
  image: "Image",
  audio: "Audio",
  video: "Video",
  pdf: "PDF",
  archive: "Archive",
  document: "Document",
  other: "File",
};

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

/** Finds the group of an item from its kind, MIME type and file extension. */
export function fileCategory(name: string, mime: string | null, kind: ItemKind | "text"): FileCategory {
  if (kind !== "file") return kind;
  const extension = extensionOf(name);
  if (extension === "pdf" || mime === "application/pdf") return "pdf";
  if (ARCHIVES.has(extension)) return "archive";
  if (DOCUMENTS.has(extension)) return "document";
  const group = mime?.split("/")[0];
  if (group === "image" || group === "audio" || group === "video") return group;
  return group === "text" ? "document" : "other";
}

/** Readable type of an item, for example "Image, PNG". */
export function fileTypeLabel(name: string, mime: string | null, kind: ItemKind | "text"): string {
  const category = fileCategory(name, mime, kind);
  const extension = kind === "file" ? extensionOf(name) : "";
  const showExtension = extension && extension.length <= 5 && category !== "pdf";
  return showExtension ? `${LABELS[category]}, ${extension.toUpperCase()}` : LABELS[category];
}
