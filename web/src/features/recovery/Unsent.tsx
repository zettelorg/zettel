import { useState } from "react";

import type { UnsentText } from "@/editor";
import { Checkbox, CopyText } from "@/ui";

/** "3 other changes of yours were not saved either": there are no words to show for them. */
function othersLine(others: number, hasText: boolean): string | null {
  if (others === 0) return null;
  const other = hasText ? "other " : "";
  const what =
    others === 1 ? `1 ${other}change of yours was` : `${others} ${other}changes of yours were`;
  return `${what} not saved either: text that was moved, deleted or formatted. There is nothing to copy of that.`;
}

export interface UnsentGateProps {
  unsent: UnsentText;
  /** Whether the person has dealt with it: copied it, or said that they do not need it. */
  onDealt: (dealt: boolean) => void;
}

/**
 * What the person typed and the server never got, with the two ways to deal with it: copy it, or
 * say that it is not needed. Whatever gives up the page it was typed on stands behind this.
 */
export function UnsentGate({ unsent, onDealt }: UnsentGateProps) {
  const [copied, setCopied] = useState(false);
  const [waived, setWaived] = useState(false);
  const others = othersLine(unsent.others, unsent.text !== "");
  return (
    <div className="flex flex-col gap-3">
      {unsent.text !== "" && (
        <CopyText
          label="Text that was not saved"
          value={unsent.text}
          onCopied={() => {
            setCopied(true);
            onDealt(true);
          }}
        />
      )}
      {others !== null && <p className="text-sm text-pretty text-ink-muted">{others}</p>}
      <Checkbox
        label="I do not need this"
        description="Go on without copying it."
        checked={waived}
        onCheckedChange={(on) => {
          setWaived(on);
          onDealt(on || copied);
        }}
      />
    </div>
  );
}
