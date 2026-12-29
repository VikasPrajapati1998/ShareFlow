import type { Offer } from "../types";
import { fileCategory, fileTypeLabel } from "../utils/fileType";
import { describeContents, formatBytes } from "../utils/format";
import { FileIcon } from "./FileIcon";
import { LongList } from "./LongList";

/** What the sender offers. Received text is only ever shown as plain text. */
export function OfferList({ offer }: { offer: Offer }) {
  return (
    <section className="card" aria-labelledby="offer-heading">
      <h2 id="offer-heading" className="mb-1 font-semibold">
        {describeContents(offer.fileCount, offer.textCount)}, {formatBytes(offer.totalBytes)}
      </h2>
      <LongList items={offer.entries} label="Offered items">
        {(entry) => (
          <li key={entry.id} className="flex items-start gap-3 py-2.5">
            <FileIcon category={fileCategory(entry.name, entry.mime, entry.kind)} />
            <div className="min-w-0 flex-1">
              <p className="font-medium break-all">
                {entry.kind === "file" ? entry.path : entry.name}
              </p>
              {entry.textPreview === null ? (
                <p className="text-sm text-muted">
                  {fileTypeLabel(entry.name, entry.mime, entry.kind)}
                </p>
              ) : (
                <p className="line-clamp-4 text-sm break-words whitespace-pre-wrap text-muted">
                  {entry.textPreview}
                </p>
              )}
            </div>
            <span className="pr-1 text-sm whitespace-nowrap text-muted tabular-nums">
              {formatBytes(entry.size)}
            </span>
          </li>
        )}
      </LongList>
    </section>
  );
}
