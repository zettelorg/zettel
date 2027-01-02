import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type EditorState, Plugin, Selection, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

import { readOutline } from "../../flat/outline";
import { closedToggles } from "../../flat/outlinePlugin";
import { shownLink } from "../../schema/shownLink";
import { blockSelection } from "../select/blockSelection";
import { shownAs } from "../shown/kind";

/**
 * Whether the text of a block is what is seen of it: a line, code, the cells of a table. Not so for a picture, the rows of a
 * database, and whatever is drawn in the place of its source, as a diagram or the preview of a link is: the caret would open that.
 */
const showsText = (node: Node): boolean =>
  !node.isLeaf && shownLink(node) === null && shownAs(node) === null;

/**
 * The first place on the page where text can be written and is seen. On a page without one the first block is chosen, as
 * where the last text was deleted: no letter writes over that. Nothing for a page without blocks, which gets its first
 * line from the first letter (`keepOneBlock.ts`).
 */
export function firstPlace(state: EditorState): Selection | null {
  const { doc } = state;
  if (doc.childCount === 0) return null;
  const first = readOutline(doc, closedToggles(state)).find(
    ({ block, hiddenBy }) => hiddenBy === null && showsText(block.node),
  );
  const caret = first && Selection.findFrom(doc.resolve(first.block.pos), 1, true);
  return caret ?? blockSelection(doc, 0);
}

/** Nobody has been in the text: its caret stands before the first block, where no letter can be. */
const isNowhere = ({ selection }: EditorState): boolean =>
  selection instanceof TextSelection && !selection.$head.parent.inlineContent;

/** Who may only read has no caret, and a place that somebody has been at stays. Nobody asks for the view to move. */
function comeIn(view: EditorView): false {
  const place = view.editable && isNowhere(view.state) ? firstPlace(view.state) : null;
  if (place) view.dispatch(view.state.tr.setSelection(place));
  return false;
}

/**
 * Whoever comes into a text with the keyboard alone has the caret in the first place for it, and what they type is there.
 * Before the first block each browser did something else with a letter: one made a line of it, and one dropped it.
 *
 * A press gives the focus first and its place after that, so nothing is done for a focus that comes with one. A press that led to
 * no place is made good by the next key.
 *
 * It comes after Tiptap's own extensions, so the text is known to have the focus by then: a formula in that place has to show its
 * source at once, or the browser moves the caret out of what is hidden.
 */
export const FirstPlace = Extension.create({
  name: "firstPlace",
  priority: 90,
  addProseMirrorPlugins() {
    let isPressed = false;
    return [
      new Plugin({
        props: {
          handleDOMEvents: {
            mousedown: (view) => {
              isPressed = !view.hasFocus();
              return false;
            },
            focus: (view) => {
              const isByPress = isPressed;
              isPressed = false;
              return !isByPress && comeIn(view);
            },
            keydown: comeIn,
          },
        },
      }),
    ];
  },
});
