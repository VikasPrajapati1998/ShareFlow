import { Laptop } from "lucide-react";
import type { ReactNode } from "react";
import type { OperatingSystem, TransportKind } from "../types";
import { osName, transportName } from "../utils/format";

interface DeviceCardProps {
  name: string;
  os: OperatingSystem;
  transport: TransportKind;
  /** Digits that must match on both screens. */
  verification?: string;
  /** Extra content, such as an action. */
  children?: ReactNode;
}

/** The other device: its name, system and connection method. */
export function DeviceCard({ name, os, transport, verification, children }: DeviceCardProps) {
  return (
    <div className="card">
      <div className="flex items-center gap-4">
        <span className="grid size-12 shrink-0 place-items-center rounded-full bg-accent-fill text-on-accent">
          <Laptop size={24} aria-hidden="true" />
        </span>
        <div className="min-w-0 flex-1">
          <p className="truncate text-lg font-semibold" title={name}>
            {name}
          </p>
          <p className="text-sm text-muted">
            {osName(os)} · {transportName(transport)}
          </p>
        </div>
        {children}
      </div>
      {verification && (
        <p className="mt-4 border-t border-line pt-4 text-sm">
          Check that both screens show{" "}
          <strong className="ml-1 text-xl font-bold tracking-widest tabular-nums">
            {verification}
          </strong>
        </p>
      )}
    </div>
  );
}
