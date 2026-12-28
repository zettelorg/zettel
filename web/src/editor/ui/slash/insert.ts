import { getNodeType } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import {
  type Command,
  type EditorState,
  type Selection,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";

import type { BlockColor } from "@/api/types";

import { type FlatBlock, indexAt, readBlocks } from "../../flat/model";
import { codeAttributes, type Target, turnInto } from "../../flat/turnInto";
import { belowFamily } from "../steps";

/** The block with the caret, if the caret is in a block of the page and not in a table. */
export function caretBlock({ doc, selection }: EditorState): FlatBlock | null {
  const { $from } = selection;
  return $from.depth === 1 ? (readBlocks(doc)[indexAt(doc, $from.pos)] ?? null) : null;
}

const below = (state: EditorState, block: FlatBlock): number =>
  belowFamily(readBlocks(state.doc), block);

/** `isEmpty`: the block with the caret has no text, and stays below what is made. */
type Blocks = (schema: Schema, indent: number, isEmpty: boolean) => Node[];

/** The caret in blocks that were put at `at`: in the first that has text, however many have none. */
function caretIn(tr: Transaction, at: number, nodes: readonly Node[]): Selection {
  let pos = at;
  for (const node of nodes) {
    if (node.isTextblock) return TextSelection.create(tr.doc, pos + 1);
    pos += node.nodeSize;
  }
  return TextSelection.near(tr.doc.resolve(at + 1));
}

/**
 * Puts new blocks next to the one with the caret, and never in its place: somebody else may be
 * typing in it. An empty block gets them above itself, and the caret stays in it; any other gets
 * them below, with the caret in the first of them that has text.
 */
export function insertBeside(make: Blocks): Command {
  return (state, dispatch) => {
    const block = caretBlock(state);
    if (!block) return false;
    const isEmpty = block.node.isTextblock && block.node.content.size === 0;
    const nodes = make(state.schema, block.indent, isEmpty);
    const { tr } = state;
    if (isEmpty) {
      dispatch?.(tr.insert(block.pos, nodes).scrollIntoView());
      return true;
    }
    const at = below(state, block);
    tr.insert(at, nodes);
    tr.setSelection(caretIn(tr, at, nodes));
    dispatch?.(tr.scrollIntoView());
    return true;
  };
}

const textBlock = (schema: Schema, attrs: Record<string, unknown> = {}): Node =>
  getNodeType("textBlock", schema).create(attrs);

/** A block without text of its own, and a line below it to go on writing in. */
const withLine =
  (make: (schema: Schema, indent: number) => Node): Blocks =>
  (schema, indent, isEmpty) => [
    make(schema, indent),
    ...(isEmpty ? [] : [textBlock(schema, { indent })]),
  ];

export const insertLeaf = (name: string, attrs: Record<string, unknown> = {}): Command =>
  insertBeside(
    withLine((schema, indent) => getNodeType(name, schema).create({ ...attrs, indent })),
  );

/** What a new line of that kind is made with. */
function made(schema: Schema, target: Target, attrs: Record<string, unknown>): Node {
  const code = codeAttributes(target);
  return code
    ? getNodeType("codeBlock", schema).create({ indent: attrs["indent"], ...code })
    : textBlock(schema, { ...attrs, ...target });
}

/**
 * A line of that kind: the empty block with the caret becomes it, by its attributes alone; a block
 * with text gets a new one below.
 */
export function makeText(target: Target, color: BlockColor | null = null): Command {
  const more = color === null ? {} : { color };
  return (state, dispatch) => {
    const block = caretBlock(state);
    if (!block) return false;
    if (!block.node.isTextblock || block.node.content.size > 0) {
      const make: Blocks = (schema, indent) => [made(schema, target, { ...more, indent })];
      return insertBeside(make)(state, dispatch);
    }
    const paint = (tr: Transaction) => {
      if (color !== null && block.node.attrs["color"] !== color) {
        tr.setNodeAttribute(block.pos, "color", color);
      }
      return tr;
    };
    const turn = dispatch && ((tr: Transaction) => dispatch(paint(tr).scrollIntoView()));
    if (turnInto(target)(state, turn)) return true;
    // It is that kind already; only the colour may be another.
    const tr = paint(state.tr);
    if (!tr.docChanged) return false;
    dispatch?.(tr);
    return true;
  };
}

const row = (schema: Schema, cell: string, columns: number): Node =>
  getNodeType("tableRow", schema).create(
    null,
    Array.from({ length: columns }, () => getNodeType(cell, schema).create()),
  );

/** Three by three with a header row, and the caret in its first cell. */
export const insertTable: Command = (state, dispatch) => {
  const block = caretBlock(state);
  if (!block) return false;
  const make = withLine((schema, indent) =>
    getNodeType("table", schema).create({ indent }, [
      row(schema, "tableHeader", 3),
      row(schema, "tableCell", 3),
      row(schema, "tableCell", 3),
    ]),
  );
  return insertBeside(make)(state, (tr) => {
    const isEmpty = block.node.isTextblock && block.node.content.size === 0;
    const table = isEmpty ? block.pos : below(state, block);
    dispatch?.(tr.setSelection(TextSelection.near(tr.doc.resolve(table + 1))));
  });
};
