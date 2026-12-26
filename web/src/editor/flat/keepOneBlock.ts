import { Extension } from "@tiptap/core";
import { type EditorState, Plugin, TextSelection, type Transaction } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

import { changedHere } from "../schema/origin";

/** A transaction that adds a first block, or null when the page already has one. */
export function addFirstBlock({ doc, schema, tr }: EditorState): Transaction | null {
  if (doc.childCount > 0) return null;
  tr.insert(0, schema.node("textBlock"));
  return tr.setSelection(TextSelection.create(tr.doc, 1));
}

/** Not a step of the history: whoever has undone everything can still redo it after a click. */
function ensureBlock(view: EditorView): boolean {
  const tr = view.editable ? addFirstBlock(view.state) : null;
  if (tr) view.dispatch(tr.setMeta("addToHistory", false));
  return false;
}

/**
 * Enter, and the first key of an input method or an accent, which write where the caret is. A letter
 * comes as text. All other keys write nothing on a page without a block.
 */
const writesAtCaret = ({ key, isComposing }: KeyboardEvent): boolean =>
  isComposing || ["Enter", "Dead", "Process", "Unidentified"].includes(key);

/** ProseMirror would insert the text where it was typed, which is outside the new block. */
function typeInFirstBlock(view: EditorView, text: string): boolean {
  const tr = view.editable ? addFirstBlock(view.state) : null;
  if (!tr) return false;
  view.dispatch(tr.insertText(text));
  return true;
}

/**
 * Two people who delete the last two blocks at once leave a page with none, so the schema has to
 * accept an empty page: under `block+` it would stop for everybody. The client that wants to write
 * adds the block, never a merge.
 */
export const KeepOneBlock = Extension.create({
  name: "keepOneBlock",
  addProseMirrorPlugins: () => [
    new Plugin({
      appendTransaction: (transactions, _before, after) =>
        changedHere(transactions) ? addFirstBlock(after) : null,
      props: {
        handleKeyDown: (view, event) => writesAtCaret(event) && ensureBlock(view),
        handleClick: ensureBlock,
        handleTextInput: (view, _from, _to, text) => typeInFirstBlock(view, text),
        handlePaste: ensureBlock,
      },
    }),
  ],
});
