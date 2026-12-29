import { useId, useState } from "react";

interface TextComposerProps {
  onAdd: (text: string) => void;
  onClose: () => void;
}

/** Field for typing or pasting a text to send. */
export function TextComposer({ onAdd, onClose }: TextComposerProps) {
  const [text, setText] = useState("");
  const id = useId();
  return (
    <form
      className="card enter"
      onSubmit={(event) => {
        event.preventDefault();
        if (text.trim() === "") return;
        onAdd(text);
        onClose();
      }}
      onKeyDown={(event) => {
        // Escape closes the field only when no text would be lost.
        if (event.key === "Escape" && text === "") onClose();
      }}
    >
      <label htmlFor={id} className="font-semibold">
        Text to send
      </label>
      <textarea
        id={id}
        autoFocus
        rows={5}
        className="field mt-2 resize-y"
        placeholder="Type or paste text"
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="mt-3 flex justify-end gap-2">
        <button type="button" className="btn btn-secondary" onClick={onClose}>
          Cancel
        </button>
        <button type="submit" className="btn btn-primary" disabled={text.trim() === ""}>
          Add text
        </button>
      </div>
    </form>
  );
}
