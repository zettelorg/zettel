import { Button } from "@/ui";

import { useStore } from "../../store";
import { type Holding, holding } from "./holding";
import type { Halt } from "./agreed";

export const HAS_SCRIPTS = "This block has scripts, and they are not running.";

/** What a script could do with what it learns here, which is all that differs between browsers. */
export const COULD: Record<Exclude<Holding, "unknown">, string> = {
  yes: "They could read what you type into the block, but this browser lets them send it nowhere.",
  no: "In this browser they could tell whoever wrote them that you looked at this block, from which address, and what you type into it.",
};

export const CANNOT =
  "They cannot reach your notes, your account or what you have copied. They can make this page slow, or stop it.";

/** Why the scripts of a source do not run any more, though this person had said yes to them. */
export const WHY: Record<Halt, string> = {
  endless: "The page stopped while the scripts of this block were running, so they do not run now.",
  flooded: "The scripts of this block were stopped: they kept the page busy.",
  greedy: "The scripts of this block were stopped: they took the keyboard.",
};

interface QuestionProps {
  /** What became of the scripts when they last ran by a yes, which is gone with that. */
  halt: Halt | null;
  allow: () => void;
}

/** Asks before the scripts of a source run, and again after they were stopped. */
export function Question({ halt, allow }: QuestionProps) {
  const isHeld = useStore(holding);
  // In a moment the browser has answered, and what is said is true for it.
  if (isHeld === "unknown") return null;
  return (
    <div className="blk-shown-note">
      <p role="status" className="grow basis-64">
        {halt === null ? HAS_SCRIPTS : WHY[halt]} {COULD[isHeld]} {CANNOT}
      </p>
      <Button size="sm" variant="outline" onClick={allow}>
        Run its scripts
      </Button>
    </div>
  );
}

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
