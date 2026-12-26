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

import { readBlocks } from "../../flat/model";
import { asOneStep } from "../steps";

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

/** Does it to the table at `index`, as one step of the undo history, and leaves the caret in it. */
export function runTableAction(editor: Editor, action: TableAction, index: number): void {
  const { state, view } = editor;
  const table = readBlocks(state.doc)[index];
  if (!table) return;
  // The menu of a table can be opened while the caret is elsewhere.
  const isThere = isInTable(state) && state.selection.$from.index(0) === index;
  if (!isThere)
    view.dispatch(state.tr.setSelection(Selection.near(state.doc.resolve(table.pos + 1))));
  asOneStep(editor, () => action.run(editor));
  view.focus();
}

/** Whether the caret, or the chosen cells, are in a table. */
export const isInTable = ({ selection }: EditorState): boolean =>
  selection.$from.depth > 1 && selection.$from.node(1).type.name === "table";

/** Whether the first row of a table is its header. */
export const hasHeaderRow = (table: Node | null): boolean =>
  table?.firstChild?.firstChild?.type.name === "tableHeader";
