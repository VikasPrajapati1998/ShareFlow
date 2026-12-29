import { Folder } from "lucide-react";
import { useState } from "react";
import type { Action } from "../hooks/useAction";
import { useDestination } from "../hooks/useDestination";
import { acceptTransfer, pickDestination, rejectTransfer } from "../services/transferService";
import type { AcceptRequest, Offer } from "../types";
import { formatBytes, plural } from "../utils/format";
import { ConfirmDialog } from "./ConfirmDialog";
import { ConflictResolver } from "./ConflictResolver";
import { Message } from "./Message";
import { OfferList } from "./OfferList";

interface OfferReviewProps {
  offer: Offer;
  /** Folder used until the user picks another one. */
  downloadDir: string;
  action: Action;
}

/** Shows the offered items and lets the user choose where to save them, accept or decline. */
export function OfferReview({ offer, downloadDir, action }: OfferReviewProps) {
  const hasFiles = offer.fileCount > 0;
  const target = useDestination(downloadDir, hasFiles);
  const [confirming, setConfirming] = useState(false);
  const { check, conflicts, actionFor } = target;

  const replaceCount = conflicts.filter(({ id }) => actionFor(id) === "replace").length;
  const ready = !hasFiles || check?.enoughSpace === true;

  const accept = async () => {
    setConfirming(false);
    const request: AcceptRequest = {
      destination: target.destination,
      // Every known conflict is listed below. A file that appears later is never replaced,
      // because the user did not confirm it.
      defaultAction: target.defaultAction === "skip" ? "skip" : "rename",
      overrides: Object.fromEntries(conflicts.map(({ id }) => [id, actionFor(id)])),
    };
    const accepted = await action.run(() => acceptTransfer(request));
    if (!accepted && hasFiles) target.recheck();
  };

  const changeFolder = () =>
    action.run(async () => {
      const folder = await pickDestination(target.destination);
      if (folder) target.setDestination(folder);
    });

  return (
    <>
      <OfferList offer={offer} />

      {hasFiles && (
        <section className="card" aria-labelledby="destination-heading">
          <h2 id="destination-heading" className="font-semibold">
            Save in
          </h2>
          <div className="mt-2 flex items-center gap-3">
            <Folder size={20} className="shrink-0 text-accent" aria-hidden="true" />
            <span className="min-w-0 flex-1 text-sm break-all">{target.destination}</span>
            <button
              type="button"
              className="btn btn-secondary btn-small"
              disabled={action.busy}
              onClick={() => void changeFolder()}
            >
              Change
            </button>
          </div>
          <p role="status" className="mt-2 text-sm text-muted">
            {target.checking && "Checking this folder…"}
            {check?.enoughSpace && `${formatBytes(check.freeBytes)} free`}
          </p>
        </section>
      )}

      {target.error && (
        <Message tone="error">
          <p>{target.error.message}</p>
          <RecheckButton onClick={target.recheck} />
        </Message>
      )}
      {check && !check.enoughSpace && (
        <Message tone="error">
          <p>
            There is not enough space. This transfer needs {formatBytes(check.requiredBytes)}, but
            only {formatBytes(check.freeBytes)} is free. Free up space or choose another folder.
          </p>
          <RecheckButton onClick={target.recheck} />
        </Message>
      )}

      {conflicts.length > 0 && (
        <ConflictResolver
          conflicts={conflicts}
          actionFor={actionFor}
          onChange={target.setAction}
          onChangeAll={target.setAllActions}
        />
      )}

      <div className="flex justify-end gap-2">
        <button
          type="button"
          className="btn btn-secondary"
          disabled={action.busy}
          onClick={() => void action.run(rejectTransfer)}
        >
          Decline
        </button>
        <button
          type="button"
          className="btn btn-primary px-6"
          disabled={!ready || action.busy}
          onClick={() => (replaceCount > 0 ? setConfirming(true) : void accept())}
        >
          Accept
        </button>
      </div>

      {confirming && (
        <ConfirmDialog
          title={`Replace ${plural(replaceCount, "file")}?`}
          confirmLabel={`Replace ${plural(replaceCount, "file")}`}
          onConfirm={() => void accept()}
          onCancel={() => setConfirming(false)}
        >
          The {replaceCount === 1 ? "file" : `${replaceCount} files`} in your folder will be
          overwritten. This cannot be undone.
        </ConfirmDialog>
      )}
    </>
  );
}

function RecheckButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" className="btn btn-secondary btn-small mt-2" onClick={onClick}>
      Check again
    </button>
  );
}
