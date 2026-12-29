import { CircleAlert, Info } from "lucide-react";
import type { ReactNode } from "react";

interface MessageProps {
  tone: "error" | "info";
  children: ReactNode;
}

/** A short inline message. Errors are announced at once. */
export function Message({ tone, children }: MessageProps) {
  const error = tone === "error";
  const Icon = error ? CircleAlert : Info;
  return (
    <div
      role={error ? "alert" : undefined}
      className={`flex items-start gap-2.5 rounded-xl px-3.5 py-2.5 text-sm ${
        error ? "bg-danger-soft text-danger" : "bg-surface-2 text-text"
      }`}
    >
      <Icon size={18} className="mt-px shrink-0" aria-hidden="true" />
      <div className="min-w-0 flex-1 break-words">{children}</div>
    </div>
  );
}
