import { useEffect, useMemo, useState } from "react";

import {
  type BlockName,
  type Halt,
  keep,
  lose,
  newYes,
  type Says,
  saysAbout,
  sourceOf,
  type Yes,
} from "./agreed";
import { settle } from "./running";

const yesOf = (says: Says | null): Yes | null => (typeof says === "object" ? says : null);

/**
 * Whether the scripts of a source run: once this person has said yes to exactly this source, and for
 * as long as that yes is there. It is gone when the scripts are stopped, and when they were running
 * while a page stopped or died.
 */
export function useScripts({ page, id }: BlockName, html: string) {
  const source = useMemo(() => sourceOf({ page, id }, html), [page, id, html]);
  // What is said about which source. Before anything starts by itself, what became of its scripts
  // in pages that are gone is looked for, which can take the yes away. A block without a name has
  // only what was said since it is on the screen, and so has a browser that keeps nothing.
  const [known, setKnown] = useState<{ html: string; says: Says | null } | null>(null);
  const isKnown = known?.html === html;
  useEffect(
    () => (isKnown ? undefined : settle(source, () => setKnown({ html, says: saysAbout(source) }))),
    [isKnown, source, html],
  );
  const says = isKnown ? known.says : null;
  const yes = yesOf(says);
  const decide = (to: Says | null) => {
    keep(source, to);
    setKnown({ html, says: to });
  };
  return {
    source,
    /** The yes by which the scripts run, `null` without one. `undefined` until that is known. */
    by: isKnown ? yes : undefined,
    halt: typeof says === "string" ? says : null,
    /** Lets exactly this source run, whatever it did before. */
    allow: () => decide(newYes()),
    forbid: yes === null ? null : () => decide(null),
    /** The scripts of a source were stopped, and the yes that they ran by is gone. */
    end: (ended: string, by: Yes, why: Halt) => {
      const about = sourceOf({ page, id }, ended);
      if (about) lose(about, by, why);
      if (ended === html && yes?.yes === by.yes) setKnown({ html, says: why });
    },
  };
}
