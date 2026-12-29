import { Trash2 } from "lucide-react";
import { useState } from "react";
import { useAction } from "../hooks/useAction";
import { clearHistory } from "../services/deviceService";
import { ConfirmDialog } from "./ConfirmDialog";
import { Message } from "./Message";

/** Deletes the transfer history after asking. */
export function ClearHistoryButton({ onCleared }: { onCleared?: () => void }) {
  const action = useAction();
  const [confirming, setConfirming] = useState(false);
  const [cleared, setCleared] = useState(false);

  const clear = async () => {
    setConfirming(false);
    setCleared(false);
    if (await action.run(clearHistory)) {
      setCleared(true);
      onCleared?.();
    }
  };

  return (
    <div className="space-y-2">
      <div className="flex items-center gap-3">
        <button
          type="button"
          className="btn btn-secondary btn-small"
          disabled={action.busy}
          onClick={() => setConfirming(true)}
        >
          <Trash2 size={16} aria-hidden="true" /> Clear history
        </button>
        <span role="status" className="text-sm text-ok">
          {cleared && "History cleared"}
        </span>
      </div>
      {action.error && <Message tone="error">{action.error.message}</Message>}
      {confirming && (
        <ConfirmDialog
          title="Clear the history?"
          confirmLabel="Clear history"
          onConfirm={() => void clear()}
          onCancel={() => setConfirming(false)}
        >
          The list of past transfers will be deleted. Your files stay where they are.
        </ConfirmDialog>
      )}
    </div>
  );
}
