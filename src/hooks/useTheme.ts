import { useLayoutEffect } from "react";
import type { ThemePreference } from "../types";

/** Applies the chosen theme to the document and follows the system when asked to. */
export function useTheme(preference: ThemePreference): void {
  // Before painting, so that the wrong colours never flash at startup.
  useLayoutEffect(() => {
    const system = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = preference === "dark" || (preference === "system" && system.matches);
      document.documentElement.dataset.theme = dark ? "dark" : "light";
    };
    apply();
    system.addEventListener("change", apply);
    return () => system.removeEventListener("change", apply);
  }, [preference]);
}
