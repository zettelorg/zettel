import { useEffect, useMemo, useState } from "react";

import { answerFor, type BlockName, nameOf } from "./agreed";
import { forgive, mayStart } from "./running";

/** Why a source that may run does not. */
export type Halt = "endless" | "flooded" | "greedy";

/**
 * Whether the scripts of a source run: once this person has said yes to exactly this source, and
 * unless it has stopped the page before. `null` as long as that is not known.
 */
export function useScripts({ page, id }: BlockName, html: string) {
  const block = useMemo(() => ({ page, id }), [page, id]);
  const answer = useMemo(() => answerFor(block, html), [block, html]);
  // What this person has said about which source since the block is on the screen.
  const [said, setSaid] = useState<{ html: string; isYes: boolean } | null>(null);
  const [started, setStarted] = useState<string | null>(null);
  const [halted, setHalted] = useState<{ html: string; why: Halt } | null>(null);
  const isYes = useMemo(
    () => (said?.html === html ? said.isYes : answer.isYes()),
    [said, html, answer],
  );
  const halt = halted?.html === html ? halted.why : null;
  const isOpen = isYes && halt === null && started !== html;
  useEffect(() => {
    if (!isOpen) return;
    return mayStart(nameOf(block), (may) => {
      if (may) setStarted(html);
      else setHalted({ html, why: "endless" });
    });
  }, [isOpen, block, html]);
  const decide = (yes: boolean) => {
    answer.keep(yes);
    setSaid({ html, isYes: yes });
    setHalted(null);
    setStarted(yes ? html : null);
    if (yes) forgive(nameOf(block));
  };
  return {
    runs: isOpen ? null : isYes && halt === null,
    halt,
    /** Lets exactly this source run, whatever it did before. */
    allow: () => decide(true),
    forbid: isYes ? () => decide(false) : null,
    end: (source: string, why: Halt) => setHalted({ html: source, why }),
  };
}
