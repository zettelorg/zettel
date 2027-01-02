import { useEffect, useState } from "react";

/** A part of a text that is a file of its own, as far as it is here: for what few texts have. */
export interface Later<Part> {
  here: Part | null;
  load: () => Promise<Part>;
}

export const later = <Part>(load: () => Promise<Part>): Later<Part> => ({ here: null, load });

/** The part, once it has come, and `null` until then or without a connection. The next one is there at once. */
export function useLater<Part>(part: Later<Part>): Part | null {
  const [here, setHere] = useState(() => part.here);
  useEffect(() => {
    if (here !== null) return undefined;
    let isOver = false;
    part.load().then(
      (come) => {
        part.here = come;
        if (!isOver) setHere(() => come);
      },
      () => undefined,
    );
    return () => {
      isOver = true;
    };
  }, [here, part]);
  return here;
}
