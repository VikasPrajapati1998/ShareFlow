import { Bluetooth, RadioTower, Wifi } from "lucide-react";
import type { TransportKind, TransportStatus } from "../types";
import { transportName } from "../utils/format";

const ICONS: Record<TransportKind, typeof Wifi> = {
  lan: Wifi,
  wifiDirect: RadioTower,
  bluetooth: Bluetooth,
};

/** Connection methods and whether each one works on this device. */
export function TransportList({ transports }: { transports: TransportStatus[] }) {
  return (
    <ul className="grid gap-x-6 gap-y-3 sm:grid-cols-3">
      {transports.map((transport) => {
        const Icon = ICONS[transport.kind];
        return (
          <li key={transport.kind} className="flex gap-3">
            <Icon
              size={18}
              className={`mt-0.5 shrink-0 ${transport.available ? "text-ok" : "text-muted"}`}
              aria-hidden="true"
            />
            <div className="min-w-0 text-sm">
              <p className="font-semibold">{transportName(transport.kind)}</p>
              <p className={transport.available ? "text-ok" : "text-muted"}>
                {transport.available ? "Available" : "Unavailable"}
              </p>
              <p className="text-[0.8125rem] leading-snug text-muted">{transport.detail}</p>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
