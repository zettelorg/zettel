import type { AccessLevel, PageNode } from "@/api/types";
import { atLeastLevel } from "@/features/sharing";

import { undoWords } from "./activity-words";
import type { Undo } from "./operations";

/** The ways to undo a change that a person goes by themselves, and that a page has to let them go. */
export type ByPerson = Exclude<Undo, "from_backup">;

/** What somebody has to have on the page for each, as the server asks for it. */
const needed: Record<ByPerson, AccessLevel> = {
  trash_it: "edit",
  trash_copy: "edit",
  restore_it: "edit",
  move_back: "edit",
  put_back: "edit",
  by_hand: "full",
};

/** Said to somebody who had the right when their token made the change, and has less by now. */
export const MAY_NOT =
  "You can no longer undo it yourself: ask somebody with full access to the page.";

/** Whether the person may undo a change of the page so, by what they have on it now. */
export const mayUndo = (undo: ByPerson, page: PageNode): boolean =>
  atLeastLevel(page.level, needed[undo]);

/** How to undo a change of the page, or that the person no longer can. */
export const undoOf = (undo: ByPerson, page: PageNode): string =>
  mayUndo(undo, page) ? undoWords[undo] : MAY_NOT;
