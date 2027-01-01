import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";

import { focusText } from "../../focusText";
import type { Range } from "../kept";

/** Where the code of the block at that place begins and ends, or `null` once the block is gone. */
function codeAt(editor: Editor, getPos: () => number | undefined): Range | null {
  const pos = getPos();
  const node = pos === undefined ? null : editor.state.doc.nodeAt(pos);
  if (pos === undefined || !node) return null;
  return { from: pos + 1, to: pos + 1 + node.content.size };
}

/** Selects all the code of the block at that place, with the focus in the text. */
export function selectAllCode(editor: Editor, getPos: () => number | undefined): void {
  const code = codeAt(editor, getPos);
  if (!code) return;
  const { state, view } = editor;
  view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, code.from, code.to)));
  focusText(editor);
}

/**
 * Gives the keyboard to the code of the block at that place. The caret stays where it was in that
 * code; coming from elsewhere, it is put at its end.
 */
export function focusCode(editor: Editor, getPos: () => number | undefined): void {
  const code = codeAt(editor, getPos);
  const { state, view } = editor;
  const { from, to } = state.selection;
  const isInside = code !== null && from >= code.from && to <= code.to;
  if (code && !isInside) {
    view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, code.to)));
  }
  focusText(editor);
}
