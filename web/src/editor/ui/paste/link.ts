import type { Editor } from "@tiptap/core";
import type { Slice } from "@tiptap/pm/model";
import { type EditorState, TextSelection, type Transaction } from "@tiptap/pm/state";

import { behind } from "../format/marks";
import { asOneStep } from "../steps";
import { asAddress } from "./address";

/** What is pasted, when it is nothing but one line of plain text. */
function plainLine({ content }: Slice): string | null {
  const [first, ...others] = content.content;
  const line = first?.isTextblock ? first.content : content;
  if (others.length > 0 || line.childCount !== 1) return null;
  const text = line.firstChild;
  return text?.isText && text.marks.length === 0 ? (text.text ?? null) : null;
}

/** Marked text in lines that may hold a link. Whole blocks and table cells are not text. */
function markedText({ selection }: EditorState): TextSelection | null {
  if (!(selection instanceof TextSelection) || selection.empty) return null;
  return selection.$from.parent.type.spec.code || selection.$to.parent.type.spec.code
    ? null
    : selection;
}

function linking(state: EditorState, typed: string, href: string): Transaction | null {
  const link = state.schema.marks["link"]?.create({ href });
  const { $from } = state.selection;
  if (!link || $from.parent.type.spec.code || !$from.parent.inlineContent) return null;
  const marked = markedText(state);
  // Over marked words the address goes on them: a mark, so the words are nobody's new text.
  if (marked) return behind(state.tr.addMark(marked.from, marked.to, link), marked);
  if (!state.selection.empty) return null;
  return state.tr.replaceSelectionWith(state.schema.text(typed.trim(), [link]), false);
}

/**
 * An address that is pasted alone becomes a link: on the words that are marked, or as its own
 * words where the caret is. In code it stays what it is, text.
 */
export function pasteAddress(editor: Editor, slice: Slice): boolean {
  const typed = plainLine(slice);
  const href = typed === null ? null : asAddress(typed);
  const tr = typed !== null && href !== null ? linking(editor.state, typed, href) : null;
  if (!tr) return false;
  asOneStep(editor, "pasteLink", () => {
    editor.view.dispatch(tr.scrollIntoView().setMeta("paste", true).setMeta("uiEvent", "paste"));
  });
  return true;
}
