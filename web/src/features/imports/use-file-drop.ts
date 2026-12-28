import { useEffect, useRef, useState, type RefObject } from "react";

/**
 * Lets files be dropped on an element, and says whether some are held over it now. Dropping is
 * for the pointer alone: whoever uses it has a button beside it that does the same for the keys.
 */
export function useFileDrop(
  zone: RefObject<HTMLElement | null>,
  onFiles: (files: File[]) => void,
): boolean {
  const [over, setOver] = useState(false);
  const latest = useRef(onFiles);
  useEffect(() => {
    latest.current = onFiles;
  });
  useEffect(() => {
    const element = zone.current;
    if (element === null) return undefined;
    const stopper = new AbortController();
    const on = (name: "dragover" | "dragleave" | "drop", handle: (event: DragEvent) => void) =>
      element.addEventListener(name, handle, { signal: stopper.signal });
    on("dragover", (event) => {
      // Without this the browser opens the file instead of handing it over.
      event.preventDefault();
      setOver(true);
    });
    on("dragleave", () => setOver(false));
    on("drop", (event) => {
      event.preventDefault();
      setOver(false);
      latest.current([...(event.dataTransfer?.files ?? [])]);
    });
    return () => stopper.abort();
  }, [zone]);
  return over;
}
