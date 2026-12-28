import { Button } from "@/ui";

import { useStore } from "../../store";
import { type Holding, holding } from "./holding";
import type { Halt } from "./useScripts";

export const HAS_SCRIPTS = "This block has scripts, and they are not running.";

/** What a script could do with what it learns here, which is all that differs between browsers. */
export const COULD: Record<Exclude<Holding, "unknown">, string> = {
  yes: "They could read what you type into the block, but this browser lets them send it nowhere.",
  no: "In this browser they could tell whoever wrote them that you looked at this block, from which address, and what you type into it.",
};

export const CANNOT =
  "They cannot reach your notes, your account or what you have copied. They can make this page slow, or stop it.";

/** Asks before the scripts of a source run. */
export function Question({ allow }: { allow: () => void }) {
  const isHeld = useStore(holding);
  // In a moment the browser has answered, and what is said is true for it.
  if (isHeld === "unknown") return null;
  return (
    <div className="blk-shown-note">
      <p role="status" className="grow basis-64">
        {HAS_SCRIPTS} {COULD[isHeld]} {CANNOT}
      </p>
      <Button size="sm" variant="outline" onClick={allow}>
        Run its scripts
      </Button>
    </div>
  );
}

export const WHY: Record<Halt, string> = {
  endless:
    "The page stopped while the scripts of this block were running, so they were not started again.",
  flooded: "The scripts of this block were stopped: they kept the page busy.",
  greedy: "The scripts of this block were stopped: they took the keyboard.",
};

interface NoteProps {
  children: string;
  action: string;
  onAction: () => void;
}

/** What became of a block, with a way to try again. */
export function Note({ children, action, onAction }: NoteProps) {
  return (
    <div className="blk-shown-note">
      <span role="status">{children}</span>
      <Button size="sm" variant="outline" onClick={onAction}>
        {action}
      </Button>
    </div>
  );
}
