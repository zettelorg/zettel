import { getMarkType } from "@tiptap/core";
import { type Command, TextSelection } from "@tiptap/pm/state";

import { addFirstBlock } from "../flat/keepOneBlock";
import { type FlatBlock, indexAt, readBlocks } from "../flat/model";
import { deleteBlocks, moveBlock, moveDown, moveUp } from "../flat/moving";
import { indent, outdent } from "../flat/nesting";
import { joinWithAbove, splitBlock } from "../flat/text";
import { type Target, turnInto } from "../flat/turnInto";
import { type Client, linesOf, pasteText, run, stopCapturing, wholePosition } from "./client";
import { deleteChosen } from "../ui/select/deleting";
import { EQUAL_LINES, isEqualText } from "./tally";
import { applyLinkField, chooseFromMenu, openLinkField, openMenu } from "./held";

const EVERYTHING = [
  ["type", 30],
  ["typeAgain", 0],
  ["typeItalic", 4],
  ["link", 3],
  ["describeImage", 3],
  ["moveImage", 3],
  ["split", 10],
  ["join", 7],
  ["indent", 10],
  ["outdent", 8],
  ["turnInto", 8],
  ["turnIntoCode", 2],
  ["moveUp", 4],
  ["moveDown", 4],
  ["drop", 3],
  ["deleteBlock", 3],
  ["deleteRange", 5],
  ["paste", 3],
  ["mark", 4],
  ["undo", 8],
  ["redo", 4],
  ["addRow", 0],
  ["addColumn", 0],
  ["deleteRow", 0],
  ["deleteColumn", 0],
  ["openMenu", 0],
  ["deleteHeld", 0],
  ["turnHeld", 0],
  ["moveHeld", 0],
  ["openLinkField", 0],
  ["applyLinkField", 0],
] as const;

export type OperationName = (typeof EVERYTHING)[number][0];

type OperationMix = readonly (readonly [OperationName, number])[];

/** What the people in a trace do, with weights. */
export const OPERATION_MIXES = {
  all: EVERYTHING,
  /** Everyday edits that have no reason to lose anything: no block is meant to go away. */
  nesting: [
    ["type", 40],
    ["indent", 20],
    ["outdent", 20],
    ["turnInto", 15],
    ["mark", 5],
  ],
  /** No operation here takes text out of its block, so every character must stay in its block. */
  arranging: [
    ["type", 40],
    ["indent", 12],
    ["outdent", 12],
    ["turnInto", 10],
    ["turnIntoCode", 4],
    ["moveUp", 8],
    ["moveDown", 8],
    ["drop", 6],
  ],
  /**
   * Whatever writes text again in another place, while others type in it. The lines of this mix are as long as
   * sentences, so that anybody can tell where a text belongs.
   */
  sentences: [
    ["type", 45],
    ["split", 14],
    ["join", 12],
    ["link", 4],
    ["paste", 3],
    ["moveUp", 5],
    ["moveDown", 5],
    ["turnInto", 4],
    ["turnIntoCode", 2],
  ],
  /** Changes to the structure of a table. Traces of this mix start with one. */
  tables: [
    ["type", 40],
    ["addRow", 8],
    ["addColumn", 8],
    ["deleteRow", 5],
    ["deleteColumn", 5],
    ["undo", 6],
    ["redo", 3],
    ["moveUp", 3],
    ["moveDown", 3],
  ],
  /** What undo and redo bring back meets what others did meanwhile. */
  undoing: [
    ["type", 25],
    ["deleteRange", 14],
    ["undo", 30],
    ["redo", 8],
    ["deleteBlock", 6],
    ["split", 6],
    ["join", 6],
  ],
  /** What people do between bursts of undo and redo. */
  bursts: [
    ["type", 20],
    ["typeItalic", 3],
    ["split", 8],
    ["join", 8],
    ["moveUp", 5],
    ["moveDown", 5],
    ["drop", 2],
    ["turnIntoCode", 3],
    ["link", 2],
    ["deleteBlock", 5],
    ["deleteRange", 9],
    ["paste", 2],
    ["indent", 1],
  ],
  /**
   * Lines that say the same are written again by everybody, and the same is typed once more. Whoever
   * gets that has to find out which is a copy of which.
   */
  copying: [
    ["typeAgain", 22],
    ["moveUp", 8],
    ["moveDown", 8],
    ["drop", 8],
    ["turnIntoCode", 6],
    ["split", 5],
    ["join", 5],
    ["deleteBlock", 4],
    ["undo", 20],
    ["redo", 14],
  ],
  /**
   * A menu or a field is opened, the others go on, and only then the command comes. It may touch
   * nothing but what it was opened for.
   */
  holding: [
    ["type", 30],
    ["openMenu", 12],
    ["deleteHeld", 5],
    ["turnHeld", 6],
    ["moveHeld", 5],
    ["openLinkField", 8],
    ["applyLinkField", 8],
    ["split", 6],
    ["join", 4],
    ["moveUp", 4],
    ["moveDown", 4],
    ["deleteBlock", 3],
    ["undo", 4],
  ],
} as const satisfies Record<string, OperationMix>;

export type MixName = keyof typeof OPERATION_MIXES;

/** What to do, and where. The numbers are in [0, 1) and scale to the current document. */
export interface Operation {
  name: OperationName;
  line: number;
  offset: number;
  extra: number;
  /** Whether it follows so closely on the one before that both are undone together. */
  isQuick?: boolean;
  /** Whether it is done where the caret is by then, and not at `line` and `offset`. */
  isHere?: boolean;
}

interface Context {
  client: Client;
  /** In [0, 1). */
  extra: number;
  /** Characters nobody used yet. */
  newText: (length: number) => string;
}

function placeCaret({ editor }: Client, { line, offset }: Operation): boolean {
  const { doc, tr } = editor.state;
  const lines = linesOf(doc);
  const target = lines[Math.floor(line * lines.length)];
  if (!target) return false;
  const pos = wholePosition(doc, target.start + Math.floor(offset * (target.size + 1)));
  editor.view.dispatch(tr.setSelection(TextSelection.create(doc, pos)));
  return true;
}

/** Leaves the caret where the selection ends, so that nothing is typed over. */
function dropRange({ editor: { state, view } }: Client): boolean {
  const { selection, tr } = state;
  if (!(selection instanceof TextSelection)) return false;
  view.dispatch(tr.setSelection(TextSelection.create(state.doc, selection.head)));
  return true;
}

/** Selects from the caret to somewhere up to a few blocks further on. */
function extendSelection({ client: { editor }, extra }: Context): boolean {
  const { doc, selection, tr } = editor.state;
  const head = Math.min(selection.from + 1 + Math.floor(extra * 12), doc.content.size);
  const range = TextSelection.between(selection.$from, doc.resolve(wholePosition(doc, head)));
  editor.view.dispatch(tr.setSelection(range));
  return !range.empty;
}

const pick = <T>(items: readonly [T, ...T[]], extra: number): T =>
  items[Math.floor(extra * items.length)] ?? items[0];

const TARGETS: readonly [Target, ...Target[]] = [
  { kind: "paragraph" },
  { kind: "heading", level: 2 },
  { kind: "bulleted" },
  { kind: "numbered" },
  { kind: "todo" },
  { kind: "toggle" },
  { kind: "quote" },
  { kind: "callout" },
];

const MARKS: readonly [[string, object], ...[string, object][]] = [
  ["bold", {}],
  ["code", {}],
  ["link", { href: "https://example.org/" }],
  ["color", { text: "rose" }],
  ["comment", { threadId: "t1" }],
  ["comment", { threadId: "t2" }],
];

const chooseImage = ({ client: { editor }, extra }: Context): FlatBlock | undefined => {
  const images = readBlocks(editor.state.doc).filter(({ node }) => node.type.name === "image");
  return images[Math.floor(extra * images.length)];
};

type Runner = (context: Context) => void;

/** Runs the command that fits the page at that moment. */
const running =
  (choose: (context: Context) => Command): Runner =>
  (context) => {
    run(context.client, choose(context));
  };

const RUNNERS: Record<OperationName, Runner> = {
  type: ({ client: { editor }, extra, newText }) => {
    editor.view.dispatch(editor.state.tr.insertText(newText(1 + Math.floor(extra * 3))));
  },
  typeAgain: ({ client: { editor }, extra }) => {
    const { doc, tr } = editor.state;
    // Also the end of one, as a split or a deletion leaves it.
    const texts = doc.children
      .flatMap(({ textContent }) => [textContent, textContent.slice(1)])
      .filter(isEqualText);
    editor.view.dispatch(tr.insertText(pick([texts[0] ?? EQUAL_LINES[0], ...texts], extra)));
  },
  typeItalic: ({ client: { editor }, newText }) => {
    const { schema, selection, tr } = editor.state;
    const type = getMarkType("italic", schema);
    const marks = selection.$from.parent.type.allowsMarkType(type) ? [type.create()] : [];
    editor.view.dispatch(tr.replaceSelectionWith(schema.text(newText(2), marks), false));
  },
  describeImage: (context) => {
    const { view } = context.client.editor;
    const image = chooseImage(context);
    const alt = context.newText(1);
    const { schema, selection, tr } = view.state;
    if (image) view.dispatch(tr.setNodeAttribute(image.pos, "alt", alt));
    else view.dispatch(tr.insert(selection.$from.after(1), schema.node("image", { alt })));
  },
  moveImage: (context) => {
    const { doc } = context.client.editor.state;
    const image = chooseImage(context);
    if (!image) return;
    const before = image.index < doc.childCount / 2 ? doc.childCount : 0;
    run(context.client, moveBlock(image.index, { before, indent: 0 }));
  },
  link: ({ client: { editor }, newText }) => {
    editor.commands.insertContent({ type: "pageLink", attrs: { pageId: newText(1) } });
  },
  split: running(() => splitBlock),
  join: running(({ client: { editor } }) =>
    joinWithAbove(indexAt(editor.state.doc, editor.state.selection.from)),
  ),
  indent: running(() => indent),
  outdent: running(() => outdent),
  turnInto: running(({ extra }) => turnInto(pick(TARGETS, extra))),
  turnIntoCode: running(() => turnInto({ kind: "code" })),
  moveUp: running(() => moveUp),
  moveDown: running(() => moveDown),
  drop: running(({ client: { editor }, extra }) => {
    const { doc, selection } = editor.state;
    const before = Math.floor(extra * (doc.childCount + 1));
    return moveBlock(indexAt(doc, selection.from), { before, indent: before % 3 });
  }),
  deleteBlock: running(() => deleteBlocks),
  deleteRange: (context) => {
    const { view } = context.client.editor;
    if (extendSelection(context)) view.dispatch(view.state.tr.deleteSelection());
  },
  paste: ({ client, newText }) => {
    pasteText(client, `${newText(2)}\n\n${newText(1)}\n\n${newText(2)}`);
  },
  mark: (context) => {
    const { editor } = context.client;
    if (extendSelection(context)) editor.commands.toggleMark(...pick(MARKS, context.extra));
  },
  addRow: ({ client }) => client.editor.commands.addRowAfter(),
  addColumn: ({ client }) => client.editor.commands.addColumnAfter(),
  deleteRow: ({ client }) => client.editor.commands.deleteRow(),
  deleteColumn: ({ client }) => client.editor.commands.deleteColumn(),
  openMenu: ({ client }) => openMenu(client),
  deleteHeld: ({ client }) => chooseFromMenu(client, "Delete", "delete", deleteChosen),
  turnHeld: ({ client, extra }) =>
    chooseFromMenu(client, "Turn into", "turnInto", turnInto(pick(TARGETS, extra)), "alone"),
  moveHeld: ({ client }) => chooseFromMenu(client, "Move up", "moveUp", moveUp),
  openLinkField: ({ client, extra }) => openLinkField(client, extra),
  applyLinkField: ({ client }) => applyLinkField(client),
  undo: ({ client }) => client.editor.commands.undo(),
  redo: ({ client }) => client.editor.commands.redo(),
};

export function perform(client: Client, operation: Operation, newText: Context["newText"]): void {
  const { view } = client.editor;
  const first = addFirstBlock(view.state);
  if (first) view.dispatch(first);
  if (operation.name !== "undo" && operation.name !== "redo") {
    const isPlaced = operation.isHere === true && dropRange(client);
    if (!isPlaced && !placeCaret(client, operation)) return;
    if (operation.isQuick !== true) stopCapturing(client);
  }
  RUNNERS[operation.name]({ client, extra: operation.extra, newText });
}
