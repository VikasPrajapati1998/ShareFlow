import {
  File,
  FileArchive,
  FileText,
  Film,
  Folder,
  Image,
  Music,
  NotebookText,
  Type,
} from "lucide-react";
import type { FileCategory } from "../utils/fileType";

const ICONS: Record<FileCategory, typeof File> = {
  folder: Folder,
  text: Type,
  image: Image,
  audio: Music,
  video: Film,
  pdf: NotebookText,
  archive: FileArchive,
  document: FileText,
  other: File,
};

/** Icon for a group of files. The type is always written next to it. */
export function FileIcon({ category }: { category: FileCategory }) {
  const Icon = ICONS[category];
  return (
    <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-surface-2 text-accent">
      <Icon size={18} aria-hidden="true" />
    </span>
  );
}
