import { Extension } from "@tiptap/core";
import { type Command, TextSelection } from "@tiptap/pm/state";

/**
 * Mod-A marks the text of the block with the caret first: a line, the code of a code block, the cell
 * in a table. The next letter then replaces that, not the page. With all of that text marked
 * already, and in a block without any, the key is left to those who mark the whole page.
 */
export const selectOwnText: Command = (state, dispatch) => {
  const { selection } = state;
  const { $from, $to } = selection;
  const isInOne =
    selection instanceof TextSelection && $from.sameParent($to) && $from.parent.inlineContent;
  if (!isInOne) return false;
  const [start, end] = [$from.start(), $from.end()];
  if (selection.from === start && selection.to === end) return false;
  dispatch?.(state.tr.setSelection(TextSelection.create(state.doc, start, end)));
  return true;
};

export const SelectText = Extension.create({
  name: "selectText",
  addKeyboardShortcuts() {
    const { editor } = this;
    return {
      "Mod-a": () => selectOwnText(editor.state, (tr) => editor.view.dispatch(tr), editor.view),
    };
  },
});
