import type { AccessLevel, PageNode, ParentRef, TokenActivity } from "@/api/types";
import { atLeastLevel } from "@/features/sharing";
import { called } from "@/features/tree";

import type { Around } from "./activity-around";
import { MAY_NOT, mayUndo, undoOf, type ByPerson } from "./activity-may";
import { undoWords } from "./activity-words";
import { aboutRename, renamedOf } from "./activity-renames";
import { deedOf, type Undo } from "./operations";
import type { Named } from "./page-names";

/** Where a page was before a program moved it, as far as the person can still go there. */
interface Place {
  /** After "It was in … before". */
  name: string;
  /** Whether the person can put a page there now, and what is in the way if not. */
  now: "open" | "in_trash" | "read_only" | "out_of_reach";
}

/** A page goes where the person may add pages. */
const nowAt = (level: AccessLevel) => (atLeastLevel(level, "edit") ? "open" : "read_only");

function placeOf(from: ParentRef, { nameOf, spaces }: Around): Place {
  if (from.in === "space") {
    // Not known is not "cannot open": the spaces may be on their way, or have failed to load.
    if (spaces === undefined) return { name: "a space", now: "open" };
    const space = spaces.find((one) => one.space.id === from.space_id);
    return space === undefined
      ? { name: "a space you cannot open", now: "out_of_reach" }
      : { name: `the space ${space.name}`, now: nowAt(space.space.level) };
  }
  const page = nameOf(from.page_id);
  return page.known === "yes"
    ? { name: called(page.node), now: page.trashed ? "in_trash" : nowAt(page.node.level) }
    : { name: "another page", now: "out_of_reach" };
}

const samePlace = (a: ParentRef, b: ParentRef | null) =>
  b !== null &&
  ((a.in === "space" && b.in === "space" && a.space_id === b.space_id) ||
    (a.in === "page" && b.in === "page" && a.page_id === b.page_id));

/** What is known about a move that a program made, for putting the page back. */
export type Moved =
  /** The line is no move, or the move was not made. */
  | { was: "no_move" }
  /** The old place is gone, or the person cannot see it. */
  | { was: "somewhere_unknown" }
  | { was: "known"; from: ParentRef; place: Place; way: Way };

/** Whether the person can move the page back now. */
type Way =
  | { is: "open"; page: PageNode }
  /** It is there again already. */
  | { is: "back" }
  /** It or the old place is in the trash, or out of reach, or nothing can be put there. */
  | { is: "closed" }
  /** They may read the page and no longer move it. */
  | { is: "not_allowed" };

function wayTo(from: ParentRef, place: Place, named: Named): Way {
  if (named.known !== "yes") return { is: "closed" };
  if (samePlace(from, named.place)) return { is: "back" };
  if (named.trashed || place.now !== "open") return { is: "closed" };
  return mayUndo("move_back", named.node)
    ? { is: "open", page: named.node }
    : { is: "not_allowed" };
}

export function movedOf(entry: TokenActivity, around: Around): Moved {
  const made = entry.outcome.kind === "done";
  if (deedOf(entry).undo !== "move_back" || !made) return { was: "no_move" };
  const from = entry.moved_from;
  if (from === null) return { was: "somewhere_unknown" };
  const place = placeOf(from, around);
  return { was: "known", from, place, way: wayTo(from, place, around.nameOf(entry.subject)) };
}

/** Why a page cannot go back, after the name of the place, as far as that is about the place. */
const placeWords: Record<Place["now"], string> = {
  open: "",
  in_trash: ", which is in the trash now",
  read_only: ", where you can no longer put a page",
  out_of_reach: "",
};

function aboutMove({ place, way }: Extract<Moved, { was: "known" }>): string {
  const before = `It was in ${place.name} before`;
  switch (way.is) {
    case "back":
      return `${before}, and is back there now.`;
    case "closed":
      return `${before}${placeWords[place.now]}.`;
    case "not_allowed":
      return `${before}. ${MAY_NOT}`;
    case "open":
      return `${before}. ${undoWords.move_back}`;
  }
}

const onlyWhen =
  (wanted: "live" | "trashed", undo: ByPerson) =>
  (named: Named): string | null =>
    named.known === "yes" && named.trashed === (wanted === "trashed")
      ? undoOf(undo, named.node)
      : null;

/**
 * What to do to put a change back, with the page as it is now: nobody is told to put a page in
 * the trash that is there already, or to restore one that is out of it again, or to do what they may
 * no longer do.
 */
const advice: Record<Exclude<Undo, "move_back" | "put_back">, (named: Named) => string | null> = {
  trash_it: onlyWhen("live", "trash_it"),
  trash_copy: onlyWhen("live", "trash_copy"),
  restore_it: (named) =>
    named.known === "yes" && !named.trashed
      ? "It is out of the trash again."
      : onlyWhen("trashed", "restore_it")(named),
  // Wherever the page is, whoever read it meanwhile has read it.
  by_hand: (named) => (named.known === "yes" ? undoOf("by_hand", named.node) : null),
  from_backup: () => undoWords.from_backup,
};

/** How a change can be put back, as far as that goes, or `null` when there is nothing to say. */
export function undoHint(entry: TokenActivity, around: Around): string | null {
  const { undo } = deedOf(entry);
  if (entry.outcome.kind !== "done" || undo === null) return null;
  if (undo === "put_back") return aboutRename(renamedOf(entry, around));
  if (undo !== "move_back") return advice[undo](around.nameOf(entry.subject));
  const moved = movedOf(entry, around);
  switch (moved.was) {
    case "no_move":
      return null;
    case "somewhere_unknown":
      return "Where it was before is gone, or you can no longer see it.";
    case "known":
      return aboutMove(moved);
  }
}
