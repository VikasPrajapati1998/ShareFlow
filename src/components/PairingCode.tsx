import { useCountdown } from "../hooks/useCountdown";
import { formatCountdown, groupCode } from "../utils/format";

interface PairingCodeProps {
  code: string;
  expiresAt: number | null;
}

/** The share code in large digits with the time it has left. */
export function PairingCode({ code, expiresAt }: PairingCodeProps) {
  return (
    <div className="card flex flex-col items-center py-8 text-center">
      <p className="text-sm font-semibold tracking-[0.18em] text-muted">SHARE CODE</p>
      <p
        className="my-2 text-[clamp(3rem,14vw,5.5rem)] leading-tight font-bold tracking-wider text-accent tabular-nums select-text"
        aria-label={`Share code ${code.split("").join(" ")}`}
        role="img"
      >
        {groupCode(code)}
      </p>
      {expiresAt !== null && <Countdown expiresAt={expiresAt} />}
    </div>
  );
}

function Countdown({ expiresAt }: { expiresAt: number }) {
  const seconds = useCountdown(expiresAt);
  return (
    <p role="timer" className="text-sm text-muted tabular-nums">
      {seconds > 0 ? `Expires in ${formatCountdown(seconds)}` : "Expiring…"}
    </p>
  );
}
