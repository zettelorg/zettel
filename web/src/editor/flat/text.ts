import type { Node } from "@tiptap/pm/model";
import { type Command, type EditorState, TextSelection, type Transaction } from "@tiptap/pm/state";

import { displayKind, type TextKind } from "../schema/kinds";
import { contentFor } from "../schema/content";
import { type FlatBlock, indexAt, isTextBlock, readBlocks, subtreeEnd } from "./model";
import { closeGap, outdent, shift } from "./nesting";
import { turnInto } from "./turnInto";

/** Whether Enter goes on with the same kind. */
const CONTINUES: Record<TextKind, boolean> = {
  paragraph: true,
  heading: false,
  bulleted: true,
  numbered: true,
  todo: true,
  toggle: false,
  quote: true,
  callout: true,
  link_preview: false,
  embed: false,
};

const kindOf = (node: Node): TextKind => displayKind(node.attrs["kind"]);

/** The text or code block with the caret. None inside a table. */
function caretBlock({ doc, selection }: EditorState | Transaction): FlatBlock | null {
  const { $from, empty } = selection;
  if (!empty || $from.depth !== 1 || !$from.parent.isTextblock) return null;
  return readBlocks(doc)[indexAt(doc, $from.pos)] ?? null;
}

/** What a new block next to `node` starts with: nothing that belongs to that one item only. */
function siblingAttributes(node: Node, indent: number) {
  const base = { ...node.attrs, id: null, indent, checked: null };
  return CONTINUES[kindOf(node)] ? base : { indent };
}

/** The first Enter in an empty item leaves the list, one level at a time. */
const leaveEmpty: Command = (state, dispatch) =>
  outdent(state, dispatch) || turnInto({ kind: "paragraph" })(state, dispatch);

/** Deleting over several blocks can leave this one, and those below it, without their parent. */
function closeGapsAround(tr: Transaction, index: number): void {
  const blocks = readBlocks(tr.doc);
  shift(tr, blocks, { from: index, to: index + 1 }, 0);
  closeGap(tr, blocks, index + 1);
}

/** Enter. The part after the caret moves to a new block; the original keeps its id. */
export const splitBlock: Command = (state, dispatch) => {
  const { selection, tr } = state;
  if (!(selection instanceof TextSelection)) return false;
  if (!selection.empty) tr.deleteSelection();
  const block = caretBlock(tr);
  if (!block || !isTextBlock(block.node)) return false;
  if (!selection.empty) closeGapsAround(tr, block.index);
  const { node, pos, indent } = block;
  if (node.content.size === 0 && kindOf(node) !== "paragraph" && selection.empty) {
    return leaveEmpty(state, dispatch);
  }
  const { $from } = tr.selection;
  if ($from.parentOffset === 0 && node.content.size > 0) {
    // Insert above instead of splitting, so the text stays in the element others are typing in.
    if (node.attrs["start"] !== null) tr.setNodeAttribute(pos, "start", null);
    tr.insert(pos, node.type.create(siblingAttributes(node, indent)));
  } else {
    // What a toggle hides or shows begins right after it.
    const depth = indent + (kindOf(node) === "toggle" ? 1 : 0);
    const attrs = { ...siblingAttributes(node, depth), start: null };
    tr.split($from.pos, 1, [{ type: node.type, attrs }]);
  }
  dispatch?.(tr.scrollIntoView());
  return true;
};

/**
 * Removes a block without text, and lets the one below take its place: its text is not written again,
 * and it keeps its kind.
 */
function removeAbove(tr: Transaction, blocks: FlatBlock[], above: FlatBlock, block: FlatBlock) {
  const run = { from: block.index, to: subtreeEnd(blocks, block.index) };
  shift(tr, blocks, run, Math.min(above.indent - block.indent, 0));
  closeGap(tr, blocks, run.to);
  tr.delete(above.pos, above.end);
}

/** Appends the text of the block to the one above. Its children go along. */
function appendToAbove(tr: Transaction, blocks: FlatBlock[], above: FlatBlock, block: FlatBlock) {
  const children = { from: block.index + 1, to: subtreeEnd(blocks, block.index) };
  shift(tr, blocks, children, above.indent - block.indent);
  closeGap(tr, blocks, children.to);
  const joint = above.end - 1;
  tr.delete(block.pos, block.end);
  tr.insert(joint, contentFor(above.node.type, block.node));
  tr.setSelection(TextSelection.create(tr.doc, joint));
}

/** Joins the block at `index` with the one above it. */
export function joinWithAbove(index: number): Command {
  return (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const [above, block] = [blocks[index - 1], blocks[index]];
    if (!above || !block?.node.isTextblock) return false;
    const { tr } = state;
    if (above.node.isTextblock && above.node.content.size > 0) {
      appendToAbove(tr, blocks, above, block);
    } else if (above.node.isTextblock || above.node.isAtom) {
      removeAbove(tr, blocks, above, block);
    } else return false;
    dispatch?.(tr.scrollIntoView());
    return true;
  };
}

/** Backspace at the start of a block: drop the formatting, then the indent, then join. */
export const joinBackward: Command = (state, dispatch) => {
  const block = caretBlock(state);
  if (!block || state.selection.$from.parentOffset > 0) return false;
  if (!isTextBlock(block.node) || kindOf(block.node) !== "paragraph") {
    return turnInto({ kind: "paragraph" })(state, dispatch);
  }
  return outdent(state, dispatch) || joinWithAbove(block.index)(state, dispatch);
};

/** Delete at the end of a block. */
export const joinForward: Command = (state, dispatch) => {
  const block = caretBlock(state);
  if (!block || state.selection.$from.parentOffset < block.node.content.size) return false;
  return joinWithAbove(block.index + 1)(state, dispatch);
};
