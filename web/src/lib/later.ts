import { useEffect, useState } from "react";

import { fetched } from "./fetched-code";

/** How far the code of a part is. */
export type Later<Parts> =
  | { is: "coming" }
  | { is: "here"; parts: Parts }
  /** It could not be fetched: the connection is gone, or the server has another version by now. */
  | {
      is: "lost";
      again: () => void;
      /** It was asked for once more, in vain: only the whole app anew brings it. */
      isStubborn: boolean;
    };

/** The code of one part, for everybody who shows it. */
interface Kept<Parts> {
  load: () => Promise<Parts>;
  /** Once it has come. */
  here: Parts | null;
}

function useKept<Parts extends object>(kept: Kept<Parts>): Later<Parts> {
  const [parts, setParts] = useState(kept.here);
  const [tries, setTries] = useState(0);
  const [failures, setFailures] = useState(0);
  const isMissing = parts === null;
  const isLost = isMissing && failures > tries;
  useEffect(() => {
    if (!isMissing) return undefined;
    let isOver = false;
    kept.load().then(
      (come) => {
        if (!isOver) setParts(come);
      },
      () => {
        if (!isOver) setFailures(tries + 1);
      },
    );
    return () => {
      isOver = true;
    };
  }, [kept, isMissing, tries]);
  useEffect(() => {
    if (!isLost) return undefined;
    const again = () => setTries(failures);
    window.addEventListener("online", again);
    return () => window.removeEventListener("online", again);
  }, [isLost, failures]);
  if (parts !== null) return { is: "here", parts };
  if (!isLost) return { is: "coming" };
  return { is: "lost", again: () => setTries(failures), isStubborn: failures > 1 };
}

/**
 * For a part of a screen whose code is a file of its own: `const useDialog = later(() => import("./dialog"))`. **If the file does not
 * come, only that part is missing**, and whoever shows it says so (`Lost`, `NoDialog`). `lazy` of React throws instead, and the
 * nearest boundary is that of the route: the text that somebody is typing in would go with it. It also remembers the failure
 * for as long as the tab is open. So `lazy` is for whole screens alone, which `later.test.tsx` holds.
 *
 * It asks again when the connection is back. An error in the code itself is none of this, and goes its usual way.
 */
export function later<Parts extends object>(load: () => Promise<Parts>): () => Later<Parts> {
  const ask = fetched(load);
  const kept: Kept<Parts> = {
    here: null,
    load: async () => {
      kept.here = await ask();
      return kept.here;
    },
  };
  return () => useKept(kept);
}
