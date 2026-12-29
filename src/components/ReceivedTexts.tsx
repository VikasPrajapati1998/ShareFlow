import { Copy, Save } from "lucide-react";
import { useEffect, useState } from "react";
import { useAction } from "../hooks/useAction";
import {
  copyReceivedText,
  pickTextFile,
  readReceivedTexts,
  saveReceivedText,
} from "../services/transferService";
import type { AppError, ReceivedText } from "../types";
import { toAppError } from "../utils/errors";
import { formatBytes } from "../utils/format";
import { Message } from "./Message";

/** The texts received in this session, shown as plain text. */
export function ReceivedTexts() {
  const [texts, setTexts] = useState<ReceivedText[]>([]);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let active = true;
    readReceivedTexts().then(
      (result) => active && setTexts(result),
      (cause) => active && setError(toAppError(cause)),
    );
    return () => {
      active = false;
    };
  }, []);

  return (
    <>
      {error && <Message tone="error">{error.message}</Message>}
      {texts.length > 0 && (
        <Message tone="info">
          Copy or save any text you want to keep before you close this screen.
        </Message>
      )}
      {texts.map((text) => (
        <TextCard key={text.id} item={text} />
      ))}
    </>
  );
}

function TextCard({ item }: { item: ReceivedText }) {
  const action = useAction();
  const [done, setDone] = useState("");

  const copy = async () => {
    setDone("");
    if (await action.run(() => copyReceivedText(item.id))) setDone("Copied");
  };

  const saveAs = async () => {
    setDone("");
    let saved = false;
    const succeeded = await action.run(async () => {
      const path = await pickTextFile(item.name);
      if (!path) return;
      await saveReceivedText(item.id, path);
      saved = true;
    });
    if (succeeded && saved) setDone("Saved");
  };

  return (
    <section className="card" aria-label={item.name}>
      <div className="flex justify-between gap-3">
        <h2 className="min-w-0 truncate font-semibold">{item.name}</h2>
        <span className="text-sm whitespace-nowrap text-muted">{formatBytes(item.size)}</span>
      </div>
      <pre
        tabIndex={0}
        className="mt-2 max-h-60 overflow-y-auto rounded-xl bg-surface-2 p-3 font-sans break-words whitespace-pre-wrap select-text"
      >
        {item.text}
      </pre>
      {item.truncated && (
        <p className="mt-2 text-sm text-muted">
          Only the beginning is shown. Copy and Save as use the full text.
        </p>
      )}
      <div className="mt-3 flex items-center gap-2">
        <button
          type="button"
          className="btn btn-secondary btn-small"
          disabled={action.busy}
          onClick={() => void copy()}
        >
          <Copy size={16} aria-hidden="true" /> Copy
        </button>
        <button
          type="button"
          className="btn btn-secondary btn-small"
          disabled={action.busy}
          onClick={() => void saveAs()}
        >
          <Save size={16} aria-hidden="true" /> Save as
        </button>
        <span role="status" className="text-sm text-ok">
          {done}
        </span>
      </div>
      {action.error && (
        <div className="mt-3">
          <Message tone="error">{action.error.message}</Message>
        </div>
      )}
    </section>
  );
}
