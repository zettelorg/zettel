import { useEffect, useState } from "react";

/** How far the fetching is. `none`: it was not asked for, or it did not come. */
export type Fetched<Parts extends object> = Parts | "coming" | "none";

/**
 * A file of its own that only some texts need, asked for by whatever needs it and fetched once. It stays here once it has
 * come, so that the next one is shown at once and nothing flickers.
 */
export function fetchedLater<Parts extends object>(
  load: () => Promise<Parts>,
): (isWanted: boolean) => Fetched<Parts> {
  let here: Parts | null = null;
  return function useLater(isWanted) {
    const [parts, setParts] = useState(here);
    const [isLost, setLost] = useState(false);
    const isAsked = isWanted && parts === null && !isLost;
    useEffect(() => {
      if (!isAsked) return undefined;
      let isOver = false;
      load().then(
        (come) => {
          here = come;
          if (!isOver) setParts(come);
        },
        () => {
          if (!isOver) setLost(true);
        },
      );
      return () => {
        isOver = true;
      };
    }, [isAsked]);
    return parts ?? (isAsked ? "coming" : "none");
  };
}
