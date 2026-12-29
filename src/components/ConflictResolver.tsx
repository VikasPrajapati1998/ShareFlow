import type { ConflictAction, DestinationCheck } from "../types";
import { plural } from "../utils/format";
import { LongList } from "./LongList";

const ALL_ACTIONS: { action: ConflictAction; label: string }[] = [
  { action: "rename", label: "Rename all" },
  { action: "skip", label: "Skip all" },
  { action: "replace", label: "Replace all" },
];

interface ConflictResolverProps {
  conflicts: DestinationCheck["conflicts"];
  actionFor: (id: number) => ConflictAction;
  onChange: (id: number, action: ConflictAction) => void;
  onChangeAll: (action: ConflictAction) => void;
}

/** Lets the user decide about files that already exist in the destination. */
export function ConflictResolver(props: ConflictResolverProps) {
  const { conflicts, actionFor, onChange, onChangeAll } = props;
  const everyIs = (action: ConflictAction) => conflicts.every(({ id }) => actionFor(id) === action);
  return (
    <section className="card" aria-labelledby="conflicts-heading">
      <h2 id="conflicts-heading" className="font-semibold">
        {plural(conflicts.length, "file")} already in this folder
      </h2>
      <p className="text-sm text-muted">
        Renaming keeps both files. Skipping keeps yours. Replacing overwrites yours.
      </p>
      <div className="my-3 flex flex-wrap gap-2">
        {ALL_ACTIONS.map(({ action, label }) => (
          <button
            key={action}
            type="button"
            className={`btn btn-small ${everyIs(action) ? "btn-primary" : "btn-secondary"}`}
            aria-pressed={everyIs(action)}
            onClick={() => onChangeAll(action)}
          >
            {label}
          </button>
        ))}
      </div>
      <LongList items={conflicts} label="Files that already exist">
        {({ id, path }) => (
          <li key={id} className="flex items-center gap-3 py-2">
            <span className="min-w-0 flex-1 text-sm break-all">{path}</span>
            <select
              className="field w-28 shrink-0"
              aria-label={`What to do with ${path}`}
              value={actionFor(id)}
              onChange={(event) => onChange(id, event.target.value as ConflictAction)}
            >
              <option value="rename">Rename</option>
              <option value="skip">Skip</option>
              <option value="replace">Replace</option>
            </select>
          </li>
        )}
      </LongList>
    </section>
  );
}
