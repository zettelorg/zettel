import { errorMessage } from "@/api/errors";
import { unknownOutcome } from "@/api/outcome";
import type { ParentRef } from "@/api/types";
import { AlertDialog } from "@/ui";

import { countedPages, UNTITLED } from "./names";
import { usePlace, type Place } from "./places";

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
  /**
   * Who the page itself is shared with, by name, as its share dialog lists them: they keep their
   * access wherever the page goes. Leave it out when that is not known; the question then says
   * that there may be such people, and never that there are none.
   */
  sharedWith?: readonly string[] | undefined;
  /** It is at the top of the reader's own private space now, so nobody loses it by the place. */
  fromPrivate?: boolean;
  /** Sends the change with the person's consent. The dialog closes when it succeeded. */
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
}

/** "Ben", "Ben and Cy", "Ben, Cy and Design". */
function listed(names: readonly string[]): string {
  const last = names.at(-1) ?? "";
  return names.length < 2 ? last : `${names.slice(0, -1).join(", ")} and ${last}`;
}

const SEPARATELY = "the people this page is shared with separately";

/**
 * Who can open the page once it is there. The place decides for everybody but the people the
 * page itself is shared with, who come along with it.
 */
function whoThen(place: Place, sharedWith: readonly string[] | undefined): string {
  const named =
    sharedWith === undefined || sharedWith.length === 0 ? "" : `: ${listed(sharedWith)}`;
  if (sharedWith?.length === 0) {
    return place.onlyMine
      ? "Only you will be able to open this page."
      : `Everyone who can open ${place.name} will be able to open this page.`;
  }
  return place.onlyMine
    ? `Only you and ${SEPARATELY} will be able to open it${named}.`
    : `Everyone who can open ${place.name} will be able to open this page, and so will ${SEPARATELY}${named}.`;
}

/** Whoever can open the pages now and not then. The place that they leave decided for them. */
function whoLoses(to: Place, fromPrivate: boolean, what: "it" | "them"): string {
  if (fromPrivate) return "";
  return to.onlyMine
    ? ` Everybody else who can open ${what} now will lose ${what}.`
    : ` People who can open ${what} only because of where ${what === "it" ? "it is" : "they are"} now will lose ${what}.`;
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
  sharedWith,
  fromPrivate = false,
  onConfirm,
  onClose,
}: AccessChangeConfirmProps) {
  const place = usePlace(destination);
  const { verb, failed } = words[action];
  const who = whoThen(place, sharedWith);
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={`${verb} “${title === "" ? UNTITLED : title}” to ${place.name}?`}
      description={`${who}${whoLoses(place, fromPrivate, "it")}`}
      confirmLabel={verb}
      onConfirm={onConfirm}
      // An answer that never came is not a refusal: the page may be where it was to go.
      failureMessage={(error) => unknownOutcome(error) ?? `${failed} ${errorMessage(error)}`}
    />
  );
}

export interface AccessChangeConfirmSeveralProps extends Pick<
  AccessChangeConfirmProps,
  "destination" | "fromPrivate" | "onConfirm" | "onClose"
> {
  /** How many pages go there. */
  count: number;
}

/** The same question about several pages that go to one place together. */
export function AccessChangeConfirmSeveral({
  count,
  destination,
  fromPrivate = false,
  onConfirm,
  onClose,
}: AccessChangeConfirmSeveralProps) {
  const place = usePlace(destination);
  const separately = "the people they are shared with separately";
  const who = place.onlyMine
    ? `Only you and ${separately} will be able to open these pages.`
    : `Everyone who can open ${place.name} will be able to open these pages, and so will ${separately}.`;
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={`Move ${countedPages(count)} to ${place.name}?`}
      description={`${who}${whoLoses(place, fromPrivate, "them")}`}
      confirmLabel="Move"
      onConfirm={onConfirm}
      failureMessage={(error) =>
        unknownOutcome(error) ?? `Not every page was moved. ${errorMessage(error)}`
      }
    />
  );
}
