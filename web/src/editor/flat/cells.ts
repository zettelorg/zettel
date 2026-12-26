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

/**
 * The same cells, all of them whole. ProseMirror's table paste loses an empty cell that the selection
 * began or ended in, and then throws, because one of the rows has no width.
 */
const wholeCells = (state: EditorState, { content, openStart, openEnd }: Slice): Slice | null =>
  isInTable(state) &&
  content.firstChild &&
  isPartOfTable(content.firstChild) &&
  openStart + openEnd > 0
    ? new Slice(content, 0, 0)
    : null;

/** A table cell has no blocks. ProseMirror would tear the table apart to make room for them. */
export const PasteIntoCells = Extension.create({
  name: "pasteIntoCells",
  priority: 950,
  addProseMirrorPlugins: () => [
    new Plugin({
      props: {
        handlePaste: (view, event, slice, isPlain) => {
          const fitting = linesFor(view.state, slice) ?? wholeCells(view.state, slice);
          if (!fitting) return false;
          const isDone = view.someProp("handlePaste", (handle) =>
            handle(view, event, fitting, isPlain),
          );
          if (isDone !== true)
            view.dispatch(view.state.tr.replaceSelection(fitting).scrollIntoView());
          return true;
        },
      },
    }),
  ],
});
