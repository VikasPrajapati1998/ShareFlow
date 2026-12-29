import { ArrowDownLeft, ArrowUpRight, History } from "lucide-react";
import { useEffect, useState } from "react";
import { ClearHistoryButton } from "../components/ClearHistoryButton";
import { Heading } from "../components/Heading";
import { LongList } from "../components/LongList";
import { Message } from "../components/Message";
import { listHistory } from "../services/deviceService";
import type { AppError, HistoryEntry, HistoryStatus } from "../types";
import { toAppError } from "../utils/errors";
import { formatBytes, formatDateTime, plural } from "../utils/format";

const STATUS: Record<HistoryStatus, { label: string; color: string }> = {
  completed: { label: "Completed", color: "text-ok" },
  failed: { label: "Failed", color: "text-danger" },
  cancelled: { label: "Cancelled", color: "text-muted" },
  declined: { label: "Declined", color: "text-muted" },
};

/** Past transfers. */
export function HistoryPage({ saveHistory }: { saveHistory: boolean }) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let active = true;
    listHistory().then(
      (result) => active && setEntries(result),
      (cause) => active && setError(toAppError(cause)),
    );
    return () => {
      active = false;
    };
  }, []);

  return (
    <div className="enter space-y-4">
      <Heading>History</Heading>
      {error && <Message tone="error">{error.message}</Message>}
      {!saveHistory && (
        <Message tone="info">New transfers are not saved. You can change this in Settings.</Message>
      )}
      {entries?.length === 0 && (
        <div className="card flex flex-col items-center py-14 text-center">
          <History size={36} strokeWidth={1.5} className="text-muted" aria-hidden="true" />
          <p className="mt-3 font-semibold">No transfers yet</p>
          <p className="text-muted">Files you send and receive will be listed here.</p>
        </div>
      )}
      {entries && entries.length > 0 && (
        <>
          <ClearHistoryButton onCleared={() => setEntries([])} />
          <div className="card">
            <LongList items={entries} label="Past transfers" fill>
              {(entry) => <HistoryRow key={entry.id} entry={entry} />}
            </LongList>
          </div>
        </>
      )}
    </div>
  );
}

function HistoryRow({ entry }: { entry: HistoryEntry }) {
  const sent = entry.direction === "sent";
  const Icon = sent ? ArrowUpRight : ArrowDownLeft;
  const status = STATUS[entry.status];
  return (
    <li data-accent={sent ? "send" : "receive"} className="flex items-start gap-3 py-3">
      <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-surface-2 text-accent">
        <Icon size={18} aria-hidden="true" />
      </span>
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium" title={entry.name}>
          {entry.name}
        </p>
        <p className="text-sm break-words text-muted">
          {sent ? "Sent" : "Received"}
          {entry.deviceName && ` ${sent ? "to" : "from"} ${entry.deviceName}`}
        </p>
        <p className="text-sm text-muted">{formatDateTime(entry.timestamp)}</p>
      </div>
      <div className="text-right text-sm whitespace-nowrap">
        <p className={`font-semibold ${status.color}`}>{status.label}</p>
        <p className="text-muted">{formatBytes(entry.size)}</p>
        {entry.fileCount > 0 && <p className="text-muted">{plural(entry.fileCount, "item")}</p>}
      </div>
    </li>
  );
}
