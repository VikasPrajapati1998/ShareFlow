import type { Progress } from "../types";
import { formatBytes, formatDuration, formatSpeed, percentOf } from "../utils/format";

interface TransferProgressProps {
  progress: Progress | null;
  /** Names the progress bar, for example "Sending". */
  label: string;
  /** False while nothing moves, such as when reconnecting. */
  moving: boolean;
}

/** Overall progress exactly as the backend reports it. */
export function TransferProgress({ progress, label, moving }: TransferProgressProps) {
  if (!progress) {
    return (
      <div className="card">
        <div role="progressbar" aria-label={label} className="h-2.5 rounded-full bg-surface-2" />
        <p className="mt-3 text-sm text-muted">Starting…</p>
      </div>
    );
  }

  const percent =
    progress.bytesTotal > 0
      ? percentOf(progress.bytesDone, progress.bytesTotal)
      : percentOf(progress.filesDone, progress.filesTotal);
  const amount = `${formatBytes(progress.bytesDone)} of ${formatBytes(progress.bytesTotal)}`;
  const remaining =
    progress.secondsRemaining === null ? "Calculating…" : formatDuration(progress.secondsRemaining);

  return (
    <div className="card">
      <p className="text-5xl font-bold tracking-tight tabular-nums">{percent}%</p>
      <div
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        aria-valuetext={`${percent}%, ${amount}`}
        className="mt-4 h-2.5 overflow-hidden rounded-full bg-surface-2"
      >
        <div
          className="h-full rounded-full bg-accent transition-[width] duration-200"
          style={{ width: `${percent}%` }}
        />
      </div>
      <p className="mt-3 h-6 truncate" title={progress.currentFile ?? undefined}>
        {progress.currentFile}
      </p>
      <dl className="mt-4 grid grid-cols-2 gap-x-6 gap-y-3 border-t border-line pt-4 text-sm sm:grid-cols-4">
        <Stat label="Done" value={amount} />
        <Stat label="Items" value={`${progress.filesDone} of ${progress.filesTotal}`} />
        <Stat label="Speed" value={moving ? formatSpeed(progress.bytesPerSecond) : "Paused"} />
        <Stat label="Time remaining" value={moving ? remaining : "Paused"} />
      </dl>
    </div>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-muted">{label}</dt>
      <dd className="font-semibold tabular-nums">{value}</dd>
    </div>
  );
}
