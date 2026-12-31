import type { Editor } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";

import type { BlockId } from "@/api/types";

import { formattingOf } from "../format/range";
import type { Range } from "../kept";
import { canEdit, idAt } from "../steps";
import { createStore, type Store } from "../store";
import type { TextHelp } from "./talk";

/** What help was asked for on one page: the marked text, or something new below a block. */
export type HelpPlace =
  | { is: "marked"; range: Range }
  /** `task`: chosen in the menu already. */
  | { is: "below"; block: BlockId; task: "continue" | null };

/** Who helps on a page, and what the person at it is having help with. One thing at a time. */
export interface HelpDesk {
  help: TextHelp;
  /** Where it was asked for, by the positions of that moment. What draws it follows the letters from then on. */
  open: Store<HelpPlace | null>;
}

export const createHelpDesk = (help: TextHelp): HelpDesk => ({
  help,
  open: createStore<HelpPlace | null>(null),
});

/** The marked text that help can be had with. Not code, and not whole blocks. */
export function helpWithMarked(editor: Editor, desk: HelpDesk): boolean {
  const { marked } = formattingOf(editor.state);
  if (marked === null || !canEdit(editor)) return false;
  desk.open.set({ is: "marked", range: marked });
  return true;
}

/** The block that the caret is in, for something new below it. */
export function helpBelow(editor: Editor, desk: HelpDesk, task: "continue" | null): boolean {
  const block = blockAtCaret(editor, editor.state);
  if (block === null || !canEdit(editor)) return false;
  desk.open.set({ is: "below", block, task });
  return true;
}

const blockAtCaret = (editor: Editor, { selection: { $head } }: EditorState): BlockId | null =>
  idAt(editor, $head.index(0));
