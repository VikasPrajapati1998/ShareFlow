import { ArrowUpRight } from "lucide-react";

/** The large Send action on the home screen. */
export function SendButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" className="tile bg-[var(--send-fill)]" onClick={onClick}>
      {/* Rings leave from the lower left corner. */}
      <svg
        viewBox="0 0 200 200"
        className="absolute bottom-0 left-0 size-full"
        preserveAspectRatio="xMinYMax slice"
        fill="none"
        stroke="#fff"
        strokeOpacity="0.16"
        strokeWidth="1.5"
        aria-hidden="true"
      >
        <circle cx="0" cy="200" r="70" />
        <circle cx="0" cy="200" r="115" />
        <circle cx="0" cy="200" r="160" />
      </svg>
      <ArrowUpRight size={52} strokeWidth={1.75} className="relative self-end" aria-hidden="true" />
      <span className="relative">
        <span className="block text-2xl font-bold tracking-wide sm:text-3xl">SEND</span>
        <span className="block text-sm">Files, folders or text</span>
      </span>
    </button>
  );
}
