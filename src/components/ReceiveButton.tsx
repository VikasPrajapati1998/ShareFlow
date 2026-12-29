import { ArrowDownLeft } from "lucide-react";

/** The large Receive action on the home screen. */
export function ReceiveButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" className="tile bg-[var(--receive-fill)]" onClick={onClick}>
      {/* Rings arrive from the upper right corner. */}
      <svg
        viewBox="0 0 200 200"
        className="absolute top-0 right-0 size-full"
        preserveAspectRatio="xMaxYMin slice"
        fill="none"
        stroke="#fff"
        strokeOpacity="0.16"
        strokeWidth="1.5"
        aria-hidden="true"
      >
        <circle cx="200" cy="0" r="70" />
        <circle cx="200" cy="0" r="115" />
        <circle cx="200" cy="0" r="160" />
      </svg>
      <ArrowDownLeft size={52} strokeWidth={1.75} className="relative" aria-hidden="true" />
      <span className="relative">
        <span className="block text-2xl font-bold tracking-wide sm:text-3xl">RECEIVE</span>
        <span className="block text-sm">Enter a six-digit code</span>
      </span>
    </button>
  );
}
