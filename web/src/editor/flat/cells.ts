import { Extension } from "@tiptap/core";
import { type Node, Slice } from "@tiptap/pm/model";
import { type Command, type EditorState, Plugin, TextSelection } from "@tiptap/pm/state";
import { isInTable } from "@tiptap/pm/tables";

import { blocksAsLines } from "../schema/content";

/**
 * Enter in a table cell begins a line. ProseMirror's own Enter would split the row, or the cell in
 * two. With several cells selected it does nothing.
 */
export const breakLineInCell: Command = (state, dispatch) => {
  if (!isInTable(state)) return false;
  const { selection, schema, tr } = state;
  if (!(selection instanceof TextSelection) || !selection.$from.sameParent(selection.$to)) {
    return true;
  }
  dispatch?.(tr.replaceSelectionWith(schema.node("hardBreak")).scrollIntoView());
  return true;
};

const isPartOfTable = ({ type }: Node): boolean => type.spec["tableRole"] !== undefined;

/** What is pasted into a table cell, as lines. `null` for text, and for cells, which fill others. */
function linesFor(state: EditorState, { content }: Slice): Slice | null {
  const [first, ...others] = content.content;
  if (!isInTable(state) || !first || first.isInline) return null;
  if (isPartOfTable(first) && (others.length === 0 || first.type.name !== "table")) return null;
  return new Slice(blocksAsLines(state.schema, content.content), 0, 0);
}

/** A table cell has no blocks. ProseMirror would tear the table apart to make room for them. */
export const PasteIntoCells = Extension.create({
  name: "pasteIntoCells",
  priority: 950,
  addProseMirrorPlugins: () => [
    new Plugin({
      props: {
        handlePaste: (view, event, slice, isPlain) => {
          const lines = linesFor(view.state, slice);
          if (!lines) return false;
          const isDone = view.someProp("handlePaste", (handle) =>
            handle(view, event, lines, isPlain),
          );
          if (isDone !== true)
            view.dispatch(view.state.tr.replaceSelection(lines).scrollIntoView());
          return true;
        },
      },
    }),
  ],
});
