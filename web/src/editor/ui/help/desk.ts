import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";

import type { BlockId } from "@/api/types";

import { formattingOf } from "../format/range";
import type { Range } from "../kept";
import type { PageDirectory } from "../pages/directory";
import { canEdit, idAt } from "../steps";
import { createStore, type Store } from "../store";
import type { TextHelp } from "./talk";

/** What help was asked for on one page: the marked text, or something new below a block. */
export type HelpPlace =
  | { is: "marked"; range: Range }
  /** `task`: chosen in the menu already. */
  | { is: "below"; block: BlockId; task: "continue" | null };

/** One press that asked for help. Another one is about another place, also while the card is open. */
export interface HelpPress {
  number: number;
  place: HelpPlace;
  /** The page at that moment. */
  page: Node;
}

/** Who helps on a page, and what the person at it is having help with. One thing at a time. */
export interface HelpDesk {
  help: TextHelp;
  /** What pages and people are called for whoever reads. */
  names: PageDirectory | null;
  /** Where it was asked for, by the positions of that moment. What draws it follows the letters from then on. */
  open: Store<HelpPress | null>;
  /** Moves the keyboard into the card, while there is one. */
  enter: Store<(() => void) | null>;
}

export const createHelpDesk = (help: TextHelp, names: PageDirectory | null): HelpDesk => ({
  help,
  names,
  open: createStore<HelpPress | null>(null),
  enter: createStore<(() => void) | null>(null),
});

let presses = 0;

function openAt(editor: Editor, desk: HelpDesk, place: HelpPlace): void {
  presses += 1;
  desk.open.set({ number: presses, place, page: editor.state.doc });
}

/** The marked text that help can be had with. Not code, and not whole blocks. */
export function helpWithMarked(editor: Editor, desk: HelpDesk): boolean {
  const { marked } = formattingOf(editor.state);
  if (marked === null || !canEdit(editor)) return false;
  openAt(editor, desk, { is: "marked", range: marked });
  return true;
}

/** The block that the caret is in, for something new below it. */
export function helpBelow(editor: Editor, desk: HelpDesk, task: "continue" | null): boolean {
  const block = blockAtCaret(editor, editor.state);
  if (block === null || !canEdit(editor)) return false;
  openAt(editor, desk, { is: "below", block, task });
  return true;
}

const blockAtCaret = (editor: Editor, { selection: { $head } }: EditorState): BlockId | null =>
  idAt(editor, $head.index(0));
