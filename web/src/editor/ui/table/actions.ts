import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type EditorState, Selection } from "@tiptap/pm/state";
import {
  BetweenHorizontalStart,
  Columns3,
  type LucideIcon,
  PanelTop,
  Rows3,
  Trash2,
} from "lucide-react";

import { focusText } from "../../focusText";
import { asOneStep, blockWithId, canEdit } from "../steps";

/** What can be done to the table with the caret. The table pads itself before each of them. */
export interface TableAction {
  id: string;
  label: string;
  icon: LucideIcon;
  isDanger: boolean;
  run: (editor: Editor) => boolean;
}

type Row = [id: string, label: string, icon: LucideIcon, run: TableAction["run"]];

const ROWS: readonly Row[] = [
  ["rowAbove", "Add row above", Rows3, (editor) => editor.commands.addRowBefore()],
  ["rowBelow", "Add row below", Rows3, (editor) => editor.commands.addRowAfter()],
  ["columnBefore", "Add column before", Columns3, (editor) => editor.commands.addColumnBefore()],
  ["columnAfter", "Add column after", Columns3, (editor) => editor.commands.addColumnAfter()],
  ["headerRow", "Header row", PanelTop, (editor) => editor.commands.toggleHeaderRow()],
  ["deleteRow", "Delete row", BetweenHorizontalStart, (editor) => editor.commands.deleteRow()],
  [
    "deleteColumn",
    "Delete column",
    BetweenHorizontalStart,
    (editor) => editor.commands.deleteColumn(),
  ],
  ["deleteTable", "Delete table", Trash2, (editor) => editor.commands.deleteTable()],
];

export const TABLE_ACTIONS: readonly TableAction[] = ROWS.map(([id, label, icon, run]) => ({
  id,
  label,
  icon,
  isDanger: id.startsWith("delete"),
  run,
}));

/**
 * Does it to the table with that id, as one step of the undo history, and leaves the caret in it.
 * The table is looked up now: others may have moved it since the menu opened, or deleted it, and
 * then nothing is done.
 */
export function runTableAction(editor: Editor, action: TableAction, id: string): void {
  const table = blockWithId(editor, id);
  if (table?.node.type.name !== "table" || !canEdit(editor)) return;
  const { state, view } = editor;
  // The menu of a table can be opened while the caret is elsewhere.
  const isThere = isInTable(state) && state.selection.$from.index(0) === table.index;
  if (!isThere)
    view.dispatch(state.tr.setSelection(Selection.near(state.doc.resolve(table.pos + 1))));
  asOneStep(editor, "table", () => action.run(editor));
  focusText(editor);
}

/** Whether the caret, or the chosen cells, are in a table. */
export const isInTable = ({ selection }: EditorState): boolean =>
  selection.$from.depth > 1 && selection.$from.node(1).type.name === "table";

/** Whether the first row of a table is its header. */
export const hasHeaderRow = (table: Node | null): boolean =>
  table?.firstChild?.firstChild?.type.name === "tableHeader";
