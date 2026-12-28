import { Fragment } from "@tiptap/pm/model";
import { type Command, type EditorState, Selection, type Transaction } from "@tiptap/pm/state";
import { StepMap } from "@tiptap/pm/transform";

import { asCopy } from "../schema/copy";
import {
  type FlatBlock,
  previousSibling,
  readBlocks,
  type Run,
  subtreeEnd,
  touchedRun,
  withChildren,
} from "./model";
import { closeGap, shift } from "./nesting";

/** The selected blocks with their children, and with the parents of those that lie deeper. */
function selectedFamily(state: EditorState, blocks: readonly FlatBlock[]): Run {
  const { from, to } = withChildren(blocks, touchedRun(state));
  const base = Math.min(...blocks.slice(from, to).map((block) => block.indent));
  const root = blocks.slice(0, from + 1).findLast((block) => block.indent <= base);
  return { from: root?.index ?? from, to };
}

interface Swap {
  from: number;
  /** Where the second run begins. */
  middle: number;
  to: number;
}

/** Keeps the selection in the text it was in. */
function followSelection(tr: Transaction, before: Selection, borders: [number, number, number]) {
  const [start, middle, end] = borders;
  const inFirst = before.from >= start && before.to <= middle;
  const inSecond = before.from >= middle && before.to <= end;
  if (inFirst || inSecond) {
    const by = inFirst ? end - middle : start - middle;
    tr.setSelection(before.map(tr.doc, StepMap.offset(by)));
  } else if (before.to > start && before.from < end) {
    tr.setSelection(Selection.near(tr.doc.resolve(start)));
  }
}

/**
 * Swaps two adjacent runs in one step. The `Node` objects are reused, so the binding recognises
 * them and writes only the shorter run again.
 */
function swap(tr: Transaction, { from, middle, to }: Swap): Transaction {
  const blocks = readBlocks(tr.doc);
  const [first, second, last] = [blocks[from], blocks[middle], blocks[to - 1]];
  if (!first || !second || !last) return tr;
  const nodes = [...blocks.slice(middle, to), ...blocks.slice(from, middle)];
  const { selection } = tr;
  tr.replaceWith(first.pos, last.end, Fragment.fromArray(nodes.map(({ node }) => node)));
  followSelection(tr, selection, [first.pos, second.pos, last.end]);
  return tr.scrollIntoView();
}

/** Swaps two runs, at the depths they are shown at. */
function exchange(state: EditorState, blocks: readonly FlatBlock[], place: Swap): Transaction {
  const { tr } = state;
  shift(tr, blocks, place, 0);
  closeGap(tr, blocks, place.to);
  return swap(tr, place);
}

/** The selected blocks and their children change places with the sibling before. */
export const moveUp: Command = (state, dispatch) => {
  const blocks = readBlocks(state.doc);
  const { from: middle, to } = selectedFamily(state, blocks);
  const sibling = previousSibling(blocks, middle);
  if (!sibling) return false;
  dispatch?.(exchange(state, blocks, { from: sibling.index, middle, to }));
  return true;
};

export const moveDown: Command = (state, dispatch) => {
  const blocks = readBlocks(state.doc);
  const { from, to: middle } = selectedFamily(state, blocks);
  const next = blocks[middle];
  if (!next || next.indent !== blocks[from]?.indent) return false;
  dispatch?.(exchange(state, blocks, { from, middle, to: subtreeEnd(blocks, middle) }));
  return true;
};

export interface Destination {
  /** Index of the block it goes above; the number of blocks for the end of the page. */
  before: number;
  /** Wanted depth. Limited to what the place allows. */
  indent: number;
}

/** Drops the block at `index`, with its children, anywhere on the page. */
export function moveBlock(index: number, { before, indent }: Destination): Command {
  return (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks[index];
    const run = { from: index, to: subtreeEnd(blocks, index) };
    if (!block || (before > run.from && before < run.to)) return false;
    const others = blocks.filter((other) => other.index < run.from || other.index >= run.to);
    const above = others.findLast((other) => other.index < before);
    const below = others.find((other) => other.index >= before);
    // Deeper than the next block's parent, or that one would change its parent.
    const deepest = above ? above.indent + 1 : 0;
    const depth = Math.min(Math.max(indent, below?.indent ?? 0), deepest);
    const { tr } = state;
    shift(tr, blocks, { from: before, to: run.from }, 0);
    shift(tr, blocks, run, depth - block.indent);
    shift(tr, blocks, { from: run.to, to: before }, 0);
    closeGap(tr, blocks, Math.max(run.to, before));
    if (before < run.from) swap(tr, { from: before, middle: run.from, to: run.to });
    else if (before > run.to) swap(tr, { from: run.from, middle: run.to, to: before });
    if (!tr.docChanged) return false;
    dispatch?.(tr);
    return true;
  };
}

/** Where a run begins and ends in the document. */
function extent(blocks: readonly FlatBlock[], { from, to }: Run): [number, number] | null {
  const [first, last] = [blocks[from], blocks[to - 1]];
  return first && last ? [first.pos, last.end] : null;
}

/** The selected blocks and their children. */
export const deleteBlocks: Command = (state, dispatch) => {
  const blocks = readBlocks(state.doc);
  const run = withChildren(blocks, touchedRun(state));
  const place = extent(blocks, run);
  if (!place) return false;
  const { tr } = state;
  closeGap(tr, blocks, run.to);
  dispatch?.(tr.delete(...place).scrollIntoView());
  return true;
};

/**
 * Puts a copy of the selected blocks and their children below them, and selects it. The copy has the
 * words and how they look, and neither the comments on them nor the mentions themselves: `asCopy`.
 */
export const duplicateBlocks: Command = (state, dispatch) => {
  const blocks = readBlocks(state.doc);
  const run = withChildren(blocks, touchedRun(state));
  const place = extent(blocks, run);
  if (!place) return false;
  const [start, end] = place;
  const { tr } = state;
  shift(tr, blocks, run, 0);
  closeGap(tr, blocks, run.to);
  const copies = tr.doc.children
    .slice(run.from, run.to)
    .map((node) => node.type.create({ ...node.attrs, id: null }, asCopy(node.content)));
  tr.insert(end, copies);
  // A child whose parent is not selected becomes a child of the block above the copy.
  shift(tr, readBlocks(tr.doc), { from: run.to, to: run.to + copies.length }, 0);
  tr.setSelection(state.selection.map(tr.doc, StepMap.offset(end - start)));
  dispatch?.(tr.scrollIntoView());
  return true;
};
