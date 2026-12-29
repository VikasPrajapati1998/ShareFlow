import { useEffect, useRef, useState } from "react";
import { onFileDrop } from "../services/transferService";

/** Passes files dropped on the window to `onPaths`. Returns true while files hover over it. */
export function useFileDrop(onPaths: (paths: string[]) => void): boolean {
  const [hovering, setHovering] = useState(false);
  const handler = useRef(onPaths);

  useEffect(() => {
    handler.current = onPaths;
  });

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    onFileDrop(
      (value) => active && setHovering(value),
      (paths) => active && handler.current(paths),
    ).then(
      (stop) => {
        if (active) unlisten = stop;
        else stop();
      },
      // Choosing files with the buttons still works, so this is not shown to the user.
      (cause) => console.error("Drag and drop is unavailable", cause),
    );
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  return hovering;
}
