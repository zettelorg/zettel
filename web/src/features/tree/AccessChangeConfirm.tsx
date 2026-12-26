import { errorMessage } from "@/api/errors";
import { unknownOutcome } from "@/api/outcome";
import type { ParentRef } from "@/api/types";
import { AlertDialog } from "@/ui";

import { UNTITLED } from "./names";
import { usePlace } from "./places";

const words = {
  move: { verb: "Move", failed: "The page was not moved." },
  restore: { verb: "Restore", failed: "The page was not restored." },
} as const satisfies Record<string, { verb: string; failed: string }>;

export interface AccessChangeConfirmProps {
  /** What brings the page there. */
  action: keyof typeof words;
  /** The title of the page, as it is. */
  title: string;
  /** Where the page is to go. */
  destination: ParentRef;
  /** Sends the change with the person's consent. The dialog closes when it succeeded. */
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
}

/**
 * The question before a page goes where other people can open it than now: the server refused
 * with `access_would_change`, and only does it once the person has agreed. A page without a list
 * of its own takes its access from where it is, so the question names that place.
 */
export function AccessChangeConfirm({
  action,
  title,
  destination,
  onConfirm,
  onClose,
}: AccessChangeConfirmProps) {
  const place = usePlace(destination);
  const { verb, failed } = words[action];
  const who = place.onlyMine
    ? "Only you will be able to open this page."
    : `Everyone who can open ${place.name} will be able to open this page.`;
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={`${verb} “${title === "" ? UNTITLED : title}” to ${place.name}?`}
      description={`${who} People who can open it only because of where it is now will lose it.`}
      confirmLabel={verb}
      onConfirm={onConfirm}
      // An answer that never came is not a refusal: the page may be where it was to go.
      failureMessage={(error) => unknownOutcome(error) ?? `${failed} ${errorMessage(error)}`}
    />
  );
}
