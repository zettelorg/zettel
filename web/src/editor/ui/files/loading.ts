import { useEffect, useState } from "react";

import type { FileId } from "@/api/types";

import type { PageFiles } from "./context";
import type { Shape } from "./record";
import { useStanding } from "./standing";
import { WAITS } from "./waits";

/** Remembers how large a picture is, once the browser has it. One without a size is none to keep. */
export function rememberShape(
  shapes: Map<string, Shape>,
  known: string,
  { naturalWidth: width, naturalHeight: height }: HTMLImageElement,
): void {
  if (width > 0 && height > 0) shapes.set(known, { width, height });
}

interface Load {
  /** How often the picture was loaded again by itself since somebody last asked for it. */
  tries: number;
  isBroken: boolean;
}

/**
 * How the loading of the picture of one file goes. A picture that does not load says nothing of
 * why, so the page is asked whether it has the file: one that it does not have is missing at once.
 * Anything else may pass, a server that is asked too often or a connection that broke, and the
 * picture is loaded again by itself after each of `WAITS`. After the last of them it stays broken
 * until somebody asks for it again. A picture that loads asks nobody.
 */
export function usePictureLoad(page: PageFiles, file: FileId) {
  const [{ tries, isBroken }, set] = useState<Load>({ tries: 0, isBroken: false });
  const standing = useStanding(page, file, isBroken);
  const wait = isBroken && standing.shown !== "missing" ? WAITS[tries] : undefined;
  useEffect(() => {
    if (wait === undefined) return undefined;
    const timer = setTimeout(() => set({ tries: tries + 1, isBroken: false }), wait);
    return () => clearTimeout(timer);
  }, [wait, tries]);
  return {
    shown: standing.shown,
    isBroken,
    /** Whether it will be loaded again by itself. */
    isWaiting: wait !== undefined,
    broke: () => set({ tries, isBroken: true }),
    again: () => {
      standing.again();
      set({ tries: 0, isBroken: false });
    },
  };
}
