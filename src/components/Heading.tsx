import { type ReactNode, useEffect, useRef } from "react";

/**
 * Page heading. When the control that had focus disappears with the previous screen,
 * the heading takes focus so that keyboard and screen reader users keep their place.
 */
export function Heading({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    if (!document.activeElement || document.activeElement === document.body) ref.current?.focus();
  }, []);

  return (
    <h1 ref={ref} tabIndex={-1} className="text-2xl font-semibold tracking-tight">
      {children}
    </h1>
  );
}
