import { ArrowLeft, History, Settings } from "lucide-react";
import { Logo } from "./Logo";

interface HeaderProps {
  /** Tailwind class that matches the width of the page below. */
  width: string;
  /** Shows a back button instead of the History and Settings buttons. */
  onBack?: () => void;
  /** Left out while a transfer is active, because leaving requires cancelling it. */
  onOpen?: (page: "history" | "settings") => void;
}

/** Top bar with the app name and secondary navigation. */
export function Header({ width, onBack, onOpen }: HeaderProps) {
  return (
    <header
      className={`mx-auto flex w-full items-center justify-between px-5 py-3.5 ${width}`}
    >
      <div className="flex items-center gap-2.5">
        <Logo size={32} />
        <span className="text-lg font-semibold tracking-tight">ShareFlow</span>
      </div>
      {onOpen && (
        <nav aria-label="More" className="flex gap-1">
          <button type="button" className="btn btn-ghost btn-small" onClick={() => onOpen("history")}>
            <History size={16} aria-hidden="true" /> History
          </button>
          <button type="button" className="btn btn-ghost btn-small" onClick={() => onOpen("settings")}>
            <Settings size={16} aria-hidden="true" /> Settings
          </button>
        </nav>
      )}
      {onBack && (
        <button type="button" className="btn btn-ghost btn-small" onClick={onBack}>
          <ArrowLeft size={16} aria-hidden="true" /> Back
        </button>
      )}
    </header>
  );
}
