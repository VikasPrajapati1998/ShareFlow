import { type ReactNode, useState } from "react";

const STEP = 200;

interface LongListProps<T> {
  items: T[];
  label: string;
  /** Uses the height of the page instead of scrolling by itself. */
  fill?: boolean;
  /** Returns an `li` element with a key. */
  children: (item: T) => ReactNode;
}

/** A scrolling list that draws large folders in steps, so the window stays responsive. */
export function LongList<T>({ items, label, fill = false, children }: LongListProps<T>) {
  const [shown, setShown] = useState(STEP);
  const hidden = items.length - shown;
  return (
    <div
      className={fill ? undefined : "max-h-72 overflow-y-auto"}
      tabIndex={fill ? undefined : 0}
      role="region"
      aria-label={label}
    >
      <ul className="divide-y divide-line">{items.slice(0, shown).map(children)}</ul>
      {hidden > 0 && (
        <button
          type="button"
          className="btn btn-ghost btn-small my-2"
          onClick={() => setShown(shown + STEP)}
        >
          Show {Math.min(hidden, STEP)} more of {hidden.toLocaleString()} hidden
        </button>
      )}
    </div>
  );
}
