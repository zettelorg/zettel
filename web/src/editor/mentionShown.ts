import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";

import type { BlockId } from "@/api/types";

/** Where the mention with this id is in the text, or `null` if it is not there any more. */
function placeOf({ state }: Editor, id: BlockId): number | null {
  let place: number | null = null;
  state.doc.descendants(({ type, attrs }, pos) => {
    if (place === null && type.name === "mention" && attrs["id"] === id) place = pos;
    return place === null;
  });
  return place;
}

/**
 * Brings a mention into view and marks it, for somebody who was told of it and comes to read it.
 * Whoever may type has the caret there, and the keyboard reads on from there. For everybody else it is
 * marked as text is that somebody has selected. `false`: the text does not have it.
 */
export function showMention(editor: Editor, id: BlockId): boolean {
  const place = placeOf(editor, id);
  if (place === null) return false;
  const { state, view } = editor;
  view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, place, place + 1)));
  const shown = view.nodeDOM(place);
  if (shown instanceof Element) shown.scrollIntoView({ block: "center" });
  if (editor.isEditable) view.focus();
  else if (shown !== null) document.getSelection()?.selectAllChildren(shown);
  return true;
}
