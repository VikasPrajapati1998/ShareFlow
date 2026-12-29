import { FilePlus, FolderPlus, Type, X } from "lucide-react";
import { useRef, useState } from "react";
import { useAction } from "../hooks/useAction";
import { useFileDrop } from "../hooks/useFileDrop";
import type { Selection } from "../hooks/useSelection";
import { pickFiles, pickFolders } from "../services/transferService";
import { type FileCategory, fileCategory, fileTypeLabel } from "../utils/fileType";
import { formatBytes, plural } from "../utils/format";
import { selectionSize, textSize } from "../utils/selection";
import { FileIcon } from "./FileIcon";
import { LongList } from "./LongList";
import { Message } from "./Message";
import { TextComposer } from "./TextComposer";

interface FileSelectorProps {
  selection: Selection;
  /** Largest total in bytes. */
  limit: number;
  /** True when the user could allow more in the settings. */
  limitCanBeRaised: boolean;
  sending: boolean;
  onSend: () => void;
}

interface Row {
  key: string;
  name: string;
  detail: string;
  category: FileCategory;
  size: number;
  remove: () => void;
}

function toRows({ items, texts, removeItem, removeText }: Selection): Row[] {
  const files = items.map((item) => ({
    key: item.path,
    name: item.name,
    detail:
      item.kind === "folder"
        ? `Folder, ${plural(item.fileCount, "file")}`
        : fileTypeLabel(item.name, item.mime, item.kind),
    category: fileCategory(item.name, item.mime, item.kind),
    size: item.size,
    remove: () => removeItem(item.path),
  }));
  const notes = texts.map(({ id, text }) => ({
    key: `text-${id}`,
    name: text.trim().slice(0, 120),
    detail: "Text",
    category: "text" as const,
    size: textSize(text),
    remove: () => removeText(id),
  }));
  return [...files, ...notes];
}

/** Lets the user collect files, folders and texts, and keeps the total within the limit. */
export function FileSelector(props: FileSelectorProps) {
  const { selection, limit, limitCanBeRaised, sending, onSend } = props;
  const [composing, setComposing] = useState(false);
  const picker = useAction();
  const listHeading = useRef<HTMLHeadingElement>(null);
  const hovering = useFileDrop((paths) => void selection.addPaths(paths));

  const rows = toRows(selection);
  const total = selectionSize(selection.items, selection.texts);
  const over = total > limit;
  const error = selection.readError ?? picker.error;

  const pick = (choose: () => Promise<string[]>) =>
    picker.run(async () => void selection.addPaths(await choose()));

  return (
    <div className="space-y-4">
      <div
        className={`rounded-[1.25rem] border-2 border-dashed px-5 py-7 text-center transition-colors ${
          hovering ? "border-accent bg-surface-2" : "border-control"
        }`}
      >
        <p className="font-semibold">{hovering ? "Drop to add" : "Drag files or folders here"}</p>
        <div className="mt-4 flex flex-wrap justify-center gap-2">
          <button
            type="button"
            className="btn btn-secondary"
            disabled={picker.busy}
            onClick={() => void pick(pickFiles)}
          >
            <FilePlus size={18} aria-hidden="true" /> Choose files
          </button>
          <button
            type="button"
            className="btn btn-secondary"
            disabled={picker.busy}
            onClick={() => void pick(pickFolders)}
          >
            <FolderPlus size={18} aria-hidden="true" /> Choose folder
          </button>
          <button
            type="button"
            className="btn btn-secondary"
            disabled={composing}
            onClick={() => setComposing(true)}
          >
            <Type size={18} aria-hidden="true" /> Add text
          </button>
        </div>
        <p role="status" className="text-sm text-muted">
          {selection.reading && <span className="mt-3 block">Reading your selection…</span>}
        </p>
      </div>

      {composing && (
        <TextComposer onAdd={selection.addText} onClose={() => setComposing(false)} />
      )}

      {error && <Message tone="error">{error.message}</Message>}

      {selection.skipped.length > 0 && (
        <Message tone="info">
          <div className="flex items-start justify-between gap-3">
            <p className="font-semibold">{plural(selection.skipped.length, "item")} left out</p>
            <button
              type="button"
              className="btn btn-ghost btn-small -my-1"
              onClick={selection.clearSkipped}
            >
              Dismiss
            </button>
          </div>
          <LongList items={selection.skipped} label="Items left out">
            {({ path, reason }) => (
              <li key={path} className="py-1.5">
                <span className="break-all">{path}</span>
                <span className="block text-muted">{reason}</span>
              </li>
            )}
          </LongList>
        </Message>
      )}

      {rows.length > 0 && (
        <section className="card" aria-labelledby="selection-heading">
          <h2 id="selection-heading" ref={listHeading} tabIndex={-1} className="mb-1 font-semibold">
            {plural(rows.length, "item")} to send
          </h2>
          <LongList items={rows} label="Items to send">
            {(row) => (
              <li key={row.key} className="flex items-center gap-3 py-2.5">
                <FileIcon category={row.category} />
                <div className="min-w-0 flex-1">
                  <p className="truncate font-medium" title={row.name}>
                    {row.name}
                  </p>
                  <p className="text-sm text-muted">{row.detail}</p>
                </div>
                <span className="text-sm whitespace-nowrap text-muted tabular-nums">
                  {formatBytes(row.size)}
                </span>
                <button
                  type="button"
                  className="btn btn-ghost btn-small mr-1"
                  aria-label={`Remove ${row.name}`}
                  onClick={() => {
                    row.remove();
                    listHeading.current?.focus();
                  }}
                >
                  <X size={16} aria-hidden="true" />
                </button>
              </li>
            )}
          </LongList>
        </section>
      )}

      {over && (
        <Message tone="error">
          Your selection is {formatBytes(total - limit)} over the {formatBytes(limit)} limit. Remove
          some items to continue{limitCanBeRaised ? ", or raise the limit in Settings" : ""}.
        </Message>
      )}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className={`tabular-nums ${over ? "font-semibold text-danger" : "text-muted"}`}>
          {formatBytes(total)} of {formatBytes(limit)}
        </p>
        <button
          type="button"
          className="btn btn-primary min-h-11 px-6"
          disabled={rows.length === 0 || over || sending || selection.reading}
          onClick={onSend}
        >
          {sending ? "Starting…" : "Get share code"}
        </button>
      </div>
    </div>
  );
}
