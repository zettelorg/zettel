import type { PageNode, ParentRef, TokenActivity } from "@/api/types";
import { called } from "@/features/tree";

import { undoWords } from "./activity-words";
import { deedOf, type Undo } from "./operations";
import type { Named } from "./page-names";
import type { SpaceChoice } from "./use-spaces";

export type NameOf = (id: string | null) => Named;

/** What a line needs to know besides itself. */
export interface Around {
  nameOf: NameOf;
  /** The person's spaces, or `undefined` as long as they are not known. */
  spaces: readonly SpaceChoice[] | undefined;
}

/** Where a page was before a program moved it, as far as the person can still go there. */
interface Place {
  /** After "It was in … before". */
  name: string;
  /** Whether a page can be put there now. */
  open: boolean;
  inTrash: boolean;
}

function placeOf(from: ParentRef, { nameOf, spaces }: Around): Place {
  if (from.in === "space") {
    // Not known is not "cannot open": the spaces may be on their way, or have failed to load.
    if (spaces === undefined) return { name: "a space", open: true, inTrash: false };
    const space = spaces.find((one) => one.space.id === from.space_id);
    return space === undefined
      ? { name: "a space you cannot open", open: false, inTrash: false }
      : { name: `the space ${space.name}`, open: true, inTrash: false };
  }
  const page = nameOf(from.page_id);
  return page.known === "yes"
    ? { name: called(page.node), open: !page.trashed, inTrash: page.trashed }
    : { name: "another page", open: false, inTrash: false };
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
  /**
   * `page` is the page to move back, or `null` when it is there already or cannot go there: it or
   * the old place is in the trash, or out of reach.
   */
  | { was: "known"; from: ParentRef; place: Place; back: boolean; page: PageNode | null };

export function movedOf(entry: TokenActivity, around: Around): Moved {
  const made = entry.outcome.kind === "done";
  if (deedOf(entry.operation).undo !== "move_back" || !made) return { was: "no_move" };
  const from = entry.moved_from;
  if (from === null) return { was: "somewhere_unknown" };
  const place = placeOf(from, around);
  const named = around.nameOf(entry.subject);
  if (named.known !== "yes") return { was: "known", from, place, back: false, page: null };
  const back = samePlace(from, named.place);
  const movable = !back && !named.trashed && place.open;
  return { was: "known", from, place, back, page: movable ? named.node : null };
}

function aboutMove(moved: Extract<Moved, { was: "known" }>): string {
  const before = `It was in ${moved.place.name} before`;
  if (moved.back) return `${before}, and is back there now.`;
  if (moved.place.inTrash) return `${before}, which is in the trash now.`;
  return moved.page === null ? `${before}.` : `${before}. ${undoWords.move_back}`;
}

/** Where the page that a line is about is now, as far as advice depends on it. */
type Now = "live" | "trashed" | "unknown";

function nowOf(named: Named): Now {
  if (named.known !== "yes") return "unknown";
  return named.trashed ? "trashed" : "live";
}

const always = (undo: Undo) => () => undoWords[undo];
const onlyWhen = (wanted: Now, undo: Undo) => (now: Now) =>
  now === wanted ? undoWords[undo] : null;

/**
 * What to do to put a change back, with the page as it is now: nobody is told to put a page in
 * the trash that is there already, or to restore one that is out of it again.
 */
const advice: Record<Exclude<Undo, "move_back">, (now: Now) => string | null> = {
  trash_it: onlyWhen("live", "trash_it"),
  trash_copy: onlyWhen("live", "trash_copy"),
  restore_it: (now) => {
    if (now === "live") return "It is out of the trash again.";
    return now === "trashed" ? undoWords.restore_it : null;
  },
  not_kept: always("not_kept"),
  // Wherever the page is, whoever read it meanwhile has read it.
  by_hand: (now) => (now === "unknown" ? null : undoWords.by_hand),
  from_backup: always("from_backup"),
};

/** How a change can be put back, as far as that goes, or `null` when there is nothing to say. */
export function undoHint(entry: TokenActivity, around: Around): string | null {
  const { undo } = deedOf(entry.operation);
  if (entry.outcome.kind !== "done" || undo === null) return null;
  if (undo !== "move_back") return advice[undo](nowOf(around.nameOf(entry.subject)));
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
