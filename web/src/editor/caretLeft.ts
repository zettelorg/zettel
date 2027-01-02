import type { Editor } from "@tiptap/core";
import { Selection, TextSelection } from "@tiptap/pm/state";

import { focusText } from "./focusText";
import { blockWithId, idAt } from "./ui/steps";

/** Where the caret was when the text had the focus and lost it by no doing of the person. */
export interface Left {
  /** The id of the block that the caret was in, and how that block read. */
  block: string | null;
  text: string;
  /** How far into the block the two ends of what was marked were. */
  anchor: number;
  head: number;
}

/** Nothing where a block is selected that has no text, such as a picture. */
export function leftAt(editor: Editor): Left | null {
  const { $anchor, $head } = editor.state.selection;
  if ($head.depth === 0) return null;
  const start = $head.start(1);
  // What was marked beyond the block is not kept: the caret is where its moving end was.
  const anchor = $anchor.index(0) === $head.index(0) ? $anchor.pos - start : $head.pos - start;
  const block = idAt(editor, $head.index(0));
  return { block, text: $head.node(1).textContent, anchor, head: $head.pos - start };
}

/**
 * Gives the text its focus back, in the block that the caret was in, found by its id. If the block
 * reads as it did, the caret is where it was in it. If it reads otherwise, the caret is at its end:
 * whoever types goes on there, and a Backspace that is held takes letters of this line and not of
 * the one above. Without the block, the focus goes nowhere.
 */
export function comeBack(editor: Editor, left: Left): void {
  const block = blockWithId(editor, left.block);
  if (block === null) return;
  const { doc, tr } = editor.state;
  const [start, end] = [block.pos + 1, block.end - 1];
  const at = (offset: number) => Math.min(start + offset, end);
  const selection =
    block.node.textContent === left.text
      ? TextSelection.create(doc, at(left.anchor), at(left.head))
      : Selection.near(doc.resolve(end), -1);
  editor.view.dispatch(tr.setSelection(selection));
  focusText(editor);
}
