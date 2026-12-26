import {
  Extension,
  type AnyExtension,
  type Attributes,
  type CommandProps,
  type RawCommands,
} from "@tiptap/core";
import { Table, TableCell, TableHeader, TableRow } from "@tiptap/extension-table";
import { DOMParser, type Schema, type TagParseRule } from "@tiptap/pm/model";
import { EditorState, Plugin, type Transaction } from "@tiptap/pm/state";
import { findTable, fixTables, fixTablesKey } from "@tiptap/pm/tables";
import { StepMap } from "@tiptap/pm/transform";

import { blockAttributes, readWhole } from "./attributes";
import { blocksAsLines } from "./content";

/** A pasted cell that claims to span a million columns would freeze the tab. */
const span = (name: "colspan" | "rowspan") => ({
  default: 1,
  parseHTML: (element: HTMLElement) =>
    readWhole(element.getAttribute(name), { min: 1, max: 100 }) ?? 1,
});

const cellAttributes: Attributes = {
  colspan: span("colspan"),
  rowspan: span("rowspan"),
  colwidth: { default: null, parseHTML: () => null, renderHTML: () => ({}) },
};

/** A cell in HTML may hold blocks, which would tear the table apart. */
const cellRule = (tag: string): TagParseRule => ({
  tag,
  getContent: (cell: globalThis.Node, schema: Schema) =>
    blocksAsLines(schema, DOMParser.fromSchema(schema).parse(cell).children),
});

/**
 * Tiptap's table plugin pads ragged tables in every client after every change. With two clients
 * online both pad the same hole, which makes a new hole. A ragged table is drawn without trouble,
 * so the repair is refused, and whoever changes the table next pads it first.
 */
export const NoAutomaticTableRepair = Extension.create({
  name: "noAutomaticTableRepair",
  addProseMirrorPlugins: () => [
    new Plugin({ filterTransaction: (tr) => tr.getMeta(fixTablesKey) === undefined }),
  ],
});

/** Pads the table around the selection, as part of the change that needs it to be complete. */
function squareUp(tr: Transaction): void {
  const table = findTable(tr.selection.$from);
  if (!table) return;
  const doc = tr.doc.type.create(null, table.node);
  const toPage = StepMap.offset(table.pos);
  for (const step of fixTables(EditorState.create({ doc }))?.steps ?? []) {
    const moved = step.map(toPage);
    if (moved) tr.step(moved);
  }
}

type TableCommand = (props: CommandProps) => boolean;

/** Does to `tr` what was done to a transaction that began where `tr` is now. */
function repeat(tr: Transaction, done: Transaction): void {
  for (const step of done.steps) tr.step(step);
  tr.setSelection(done.selection.getBookmark().resolve(tr.doc));
}

/**
 * Tiptap's table commands throw on a ragged table. They also expect to be the first to change their
 * transaction: after the padding they would insert cells in the middle of other cells' text.
 */
const onSquareTable =
  (command: () => TableCommand): (() => TableCommand) =>
  () =>
  (props) => {
    const { tr, dispatch } = props;
    squareUp(tr);
    const state = EditorState.create({ doc: tr.doc, selection: tr.selection });
    return command()({
      ...props,
      state,
      dispatch: dispatch && ((done: Transaction) => repeat(tr, done)),
    });
  };

const STRUCTURE_COMMANDS = [
  "addColumnBefore",
  "addColumnAfter",
  "deleteColumn",
  "addRowBefore",
  "addRowAfter",
  "deleteRow",
  "mergeCells",
  "splitCell",
  "mergeOrSplit",
  "toggleHeaderColumn",
  "toggleHeaderRow",
  "toggleHeaderCell",
] as const satisfies readonly (keyof RawCommands)[];

/** Rows and cells may be missing: two people who each delete one of the last two leave none. */
export const tableNodes: AnyExtension[] = [
  Table.extend({
    content: "tableRow*",
    addAttributes: () => blockAttributes,
    addCommands() {
      const commands: Partial<RawCommands> = { ...this.parent?.() };
      for (const name of STRUCTURE_COMMANDS) {
        const command = commands[name];
        if (command) commands[name] = onSquareTable(command);
      }
      return commands;
    },
  }).configure({ resizable: false }),
  TableRow,
  TableCell.extend({
    content: "inline*",
    addAttributes: () => cellAttributes,
    parseHTML: () => [cellRule("td")],
  }),
  TableHeader.extend({
    content: "inline*",
    addAttributes: () => cellAttributes,
    parseHTML: () => [cellRule("th")],
  }),
];
