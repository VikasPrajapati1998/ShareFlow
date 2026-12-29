import { useId } from "react";

interface SwitchProps {
  label: string;
  detail: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

/** An on/off setting with its explanation. */
export function Switch({ label, detail, checked, onChange }: SwitchProps) {
  const labelId = useId();
  const detailId = useId();
  return (
    <div className="flex items-center justify-between gap-4 py-3">
      <div>
        <p id={labelId} className="font-medium">
          {label}
        </p>
        <p id={detailId} className="text-sm text-muted">
          {detail}
        </p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-labelledby={labelId}
        aria-describedby={detailId}
        className={`flex h-7 w-12 shrink-0 items-center rounded-full border p-0.5 transition-colors ${
          checked ? "border-transparent bg-accent-fill" : "border-control bg-surface-2"
        }`}
        onClick={() => onChange(!checked)}
      >
        <span
          className={`size-5 rounded-full transition-transform ${
            checked ? "translate-x-5 bg-on-accent" : "bg-control"
          }`}
        />
      </button>
    </div>
  );
}
