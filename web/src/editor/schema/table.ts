import {
  type AnyExtension,
  type Attributes,
  type CommandProps,
  type Editor,
  Extension,
  Node,
} from "@tiptap/core";
import { DOMParser, type Schema, type TagParseRule } from "@tiptap/pm/model";
import {
  type Command,
  EditorState,
  Plugin,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";
import {
  addColumnAfter,
  addColumnBefore,
  addRowAfter,
  addRowBefore,
  CellSelection,
  deleteColumn,
  deleteRow,
  deleteTable,
  findTable,
  fixTables,
  fixTablesKey,
  goToNextCell,
  tableEditing,
  toggleHeader,
} from "@tiptap/pm/tables";
import { StepMap } from "@tiptap/pm/transform";
import type { NodeView } from "@tiptap/pm/view";

import { blockAttributes, readWhole } from "./attributes";
import { blocksAsLines } from "./content";

/** A pasted cell that claims to span a million columns would freeze the tab. */
const span = (name: "colspan" | "rowspan") => ({
  default: 1,
  parseHTML: (element: HTMLElement) =>
    readWhole(element.getAttribute(name), { min: 1, max: 100 }) ?? 1,
  renderHTML: ({ [name]: value }: Record<string, unknown>) =>
    value === 1 ? {} : { [name]: value },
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
 * ProseMirror's table plugin pads ragged tables in every client after every change. With two clients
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
 * ProseMirror's table commands throw on a ragged table. They also expect to be the first to change their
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

/** The commands of ProseMirror, each of which leaves the caret where it is. */
const plain =
  (command: Command): (() => TableCommand) =>
  () =>
  ({ state, dispatch }) =>
    command(state, dispatch);

/** Leaves the caret in the table when the row or the column that it was in goes, and not in the line below. */
const stayingIn =
  (command: Command): (() => TableCommand) =>
  () =>
  ({ state, dispatch }) => {
    const table = findTable(state.selection.$from);
    const stay = (tr: Transaction) => {
      const pos = table && tr.mapping.map(table.pos);
      const left = pos === null ? null : tr.doc.nodeAt(pos);
      if (pos !== null && left && findTable(tr.selection.$from)?.pos !== pos) {
        const end = tr.doc.resolve(pos + left.nodeSize - 1);
        tr.setSelection(TextSelection.near(end, -1));
      }
      dispatch?.(tr);
    };
    return command(state, dispatch && stay);
  };

/** What can be done to a table. Cells are not merged, and pasted ones that are stay as they are. */
const commands = {
  addColumnBefore: onSquareTable(plain(addColumnBefore)),
  addColumnAfter: onSquareTable(plain(addColumnAfter)),
  deleteColumn: onSquareTable(stayingIn(deleteColumn)),
  addRowBefore: onSquareTable(plain(addRowBefore)),
  addRowAfter: onSquareTable(plain(addRowAfter)),
  deleteRow: onSquareTable(stayingIn(deleteRow)),
  toggleHeaderRow: onSquareTable(plain(toggleHeader("row"))),
  deleteTable: plain(deleteTable),
  goToNextCell: plain(goToNextCell(1)),
  goToPreviousCell: plain(goToNextCell(-1)),
};

type OwnCommands = typeof commands;

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    table: { [Name in keyof OwnCommands]: () => ReturnType };
  }
}

/**
 * With every cell of the table selected, the keys that delete take the table and not only what is in it. The cells
 * are counted: a row can be empty, and a cell can say that it reaches below the last row.
 */
const deleteWhole = ({ editor }: { editor: Editor }): boolean => {
  const { selection } = editor.state;
  if (!(selection instanceof CellSelection)) return false;
  const table = findTable(selection.$anchorCell);
  const cells = table?.node.children.reduce((sum, row) => sum + row.childCount, 0);
  return cells === selection.ranges.length && editor.commands.deleteTable();
};

/** The next cell. Behind the last one a row is added, to go on in. */
const goOn = ({ editor }: { editor: Editor }): boolean => {
  if (editor.commands.goToNextCell()) return true;
  if (!editor.can().addRowAfter()) return false;
  return editor.chain().addRowAfter().goToNextCell().run();
};

/**
 * Selected cells stay selected for the menu of the right button. ProseMirror would put the caret where
 * it is pressed.
 */
const KeepCellsForMenu = new Plugin({
  props: {
    handleDOMEvents: {
      mousedown: (view, event) => {
        const { selection } = view.state;
        if (event.button !== 2 || !(selection instanceof CellSelection)) return false;
        const pos = view.posAtCoords({ left: event.clientX, top: event.clientY })?.pos;
        const cells: { from: number; to: number }[] = [];
        selection.forEachCell((one, at) => cells.push({ from: at, to: at + one.nodeSize }));
        const isIn = pos !== undefined && cells.some(({ from, to }) => pos >= from && pos < to);
        if (!isIn || cells.length < 2) return false;
        event.preventDefault();
        return true;
      },
    },
  },
});

/** A table in a box of its own, which scrolls sideways where the page is too narrow for it. */
function tableView(): NodeView {
  const dom = document.createElement("div");
  const contentDOM = document.createElement("tbody");
  dom.className = "tableWrapper";
  dom.appendChild(document.createElement("table")).appendChild(contentDOM);
  return {
    dom,
    contentDOM,
    // What a browser does to the elements around the rows is nothing that was written.
    ignoreMutation: ({ type, target }) => type !== "selection" && !contentDOM.contains(target),
  };
}

/** Rows and cells may be missing: two people who each delete one of the last two leave none. */
const Table = Node.create({
  name: "table",
  group: "block",
  content: "tableRow*",
  isolating: true,
  addAttributes: () => blockAttributes,
  parseHTML: () => [{ tag: "table" }],
  renderHTML: ({ HTMLAttributes }) => ["table", HTMLAttributes, ["tbody", 0]],
  addNodeView: () => tableView,
  addCommands: () => commands,
  addKeyboardShortcuts: () => ({
    Tab: goOn,
    "Shift-Tab": ({ editor }) => editor.commands.goToPreviousCell(),
    Backspace: deleteWhole,
    "Mod-Backspace": deleteWhole,
    Delete: deleteWhole,
    "Mod-Delete": deleteWhole,
  }),
  addProseMirrorPlugins: () => [tableEditing(), KeepCellsForMenu],
  // By these ProseMirror knows the parts of a table.
  extendNodeSchema: ({ name }) => {
    const tableRole = ROLES.get(name);
    return tableRole === undefined ? {} : { tableRole };
  },
});

const ROLES = new Map([
  ["table", "table"],
  ["tableRow", "row"],
  ["tableCell", "cell"],
  ["tableHeader", "header_cell"],
]);

const TableRow = Node.create({
  name: "tableRow",
  content: "(tableCell | tableHeader)*",
  parseHTML: () => [{ tag: "tr" }],
  renderHTML: ({ HTMLAttributes }) => ["tr", HTMLAttributes, 0],
});

const cell = (name: "tableCell" | "tableHeader", tag: "td" | "th") =>
  Node.create({
    name,
    content: "inline*",
    isolating: true,
    addAttributes: () => cellAttributes,
    parseHTML: () => [cellRule(tag)],
    renderHTML: ({ HTMLAttributes }) => [tag, HTMLAttributes, 0],
  });

export const tableNodes: AnyExtension[] = [
  Table,
  TableRow,
  cell("tableCell", "td"),
  cell("tableHeader", "th"),
];
