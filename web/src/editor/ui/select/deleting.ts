import type { Editor } from "@tiptap/core";
import { deleteSelection } from "@tiptap/pm/commands";
import {
  type Command,
  type EditorState,
  NodeSelection,
  type Selection,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";

import { deleteBlocks } from "../../flat/moving";
import { readOutline } from "../../flat/outline";
import { closedToggles } from "../../flat/outlinePlugin";
import { canEdit, runAsStep } from "../steps";
import { blockSelection, holdsBlocks } from "./blockSelection";

/**
 * Where somebody goes on writing once blocks are gone from `at`: at the end of the text above, else
 * at the start of the text below. A page without any text has a block chosen, which no letter
 * writes over, and an empty page gets its first line from whoever keeps one there.
 */
function writingPlace(state: EditorState, { doc }: Transaction, at: number): Selection | null {
  if (doc.childCount === 0) return null;
  const below = doc.resolve(at).index(0);
  // A caret in what a closed toggle hides would open it.
  const lines = readOutline(doc, closedToggles(state)).flatMap(({ block, hiddenBy }) =>
    block.node.isTextblock && hiddenBy === null ? [block] : [],
  );
  const above = lines.findLast(({ index }) => index < below);
  if (above) return TextSelection.create(doc, above.end - 1);
  const [next] = lines;
  if (next) return TextSelection.create(doc, next.pos + 1);
  return blockSelection(doc, Math.min(below, doc.childCount - 1));
}

/** A block that is selected by itself goes alone. Chosen blocks take those below them along. */
const removing = ({ selection }: EditorState): Command =>
  selection instanceof NodeSelection && selection.node.isBlock ? deleteSelection : deleteBlocks;

/**
 * Deletes the blocks the selection holds or touches, and leaves the caret in text. Whatever takes
 * blocks away as a whole does it with this: a key, the menu of a block, a cut. The block that moves
 * up into their place is never left selected, where the next letter would take its place.
 */
export const deleteChosen: Command = (state, dispatch) => {
  const remove = removing(state);
  if (!dispatch) return remove(state);
  const removed: Transaction[] = [];
  remove(state, (tr) => {
    removed.push(tr);
  });
  const [tr] = removed;
  if (!tr) return false;
  const place = writingPlace(state, tr, tr.mapping.map(state.selection.from, -1));
  dispatch((place ? tr.setSelection(place) : tr).scrollIntoView());
  return true;
};

/**
 * A cut of whole blocks: they go to the clipboard as a copy of them does, and from the page as
 * Delete takes them, in one step. Tells whether there were whole blocks to cut.
 */
export function cutChosen(editor: Editor, event: ClipboardEvent): boolean {
  const { view } = editor;
  const data = event.clipboardData;
  if (!data || !holdsBlocks(view.state) || !canEdit(editor)) return false;
  const { dom, text } = view.serializeForClipboard(view.state.selection.content());
  event.preventDefault();
  data.clearData();
  data.setData("text/html", dom.innerHTML);
  data.setData("text/plain", text);
  runAsStep(editor, "cut", deleteChosen);
  return true;
}
