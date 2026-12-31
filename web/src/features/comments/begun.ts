import { useState } from "react";

import { commentDraftsOf } from "@/api/comment-drafts";
import type { PageId } from "@/api/types";

import type { Desk, OnWords } from "./desk";
import type { PanelView } from "./use-comments";

const START = "words:";

/** Whether words were typed for a comment on marked words. */
export const isOnWords = (draft: string): boolean => draft.startsWith(START);

/** How many places this browser window has given out. No comment gets the place of another one. */
let given = 0;

/**
 * Where the words of a new comment on marked words are kept: with those that were typed for one
 * before and not sent, so that they are in the field again. A comment that is on its way keeps its
 * place for itself, or the next one would begin with its words. **A new place is a new name**: what became
 * of the comment that had the place before is told by that name (`Desk.problem`).
 */
function placeFor(page: PageId, isOnItsWay: Desk["isOnItsWay"]): string {
  const kept = commentDraftsOf(page).map(({ place }) => place);
  const waiting = kept.find((place) => isOnWords(place) && !isOnItsWay(place));
  if (waiting !== undefined) return waiting;
  for (;;) {
    given += 1;
    const place = `${START}${page}:${given}`;
    if (!kept.includes(place)) return place;
  }
}

/** The comment on marked words that was begun last: chosen once for each turn, and kept while it is written. */
export function useBegun(panel: PanelView, page: PageId, { isOnItsWay }: Desk): OnWords {
  const [begun, setBegun] = useState<OnWords>({ at: "words", draft: "", turn: 0 });
  if (panel.is !== "words" || panel.turn === begun.turn) return begun;
  const next = {
    at: "words",
    draft: panel.draft ?? placeFor(page, isOnItsWay),
    turn: panel.turn,
  } as const;
  setBegun(next);
  return next;
}
