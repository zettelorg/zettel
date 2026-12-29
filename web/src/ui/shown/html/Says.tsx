import { Note } from "../Note";
import { HAS_SCRIPTS, LOST } from "./words";

interface SaysProps {
  isLost: boolean;
  hasScript: boolean;
  again: () => void;
}

/** What has to be said about a block that shows something, at most one thing. */
export function Says({ isLost, hasScript, again }: SaysProps) {
  if (isLost) {
    return (
      <Note action="Try again" onAction={again}>
        {LOST}
      </Note>
    );
  }
  return hasScript ? (
    <p role="status" className="blk-shown-note">
      {HAS_SCRIPTS}
    </p>
  ) : null;
}
