import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";

import type { BlockId } from "@/api/types";

import { readIndent } from "../schema/attributes";
import { readId } from "../schema/ids";

/**
 * One top-level block. The document is a flat list: a block's children are the blocks right after it
 * with a larger indent.
 */
export interface FlatBlock {
  index: number;
  pos: number;
  /** The position just after it. */
  end: number;
  /**
   * The indent as it is shown: at most one more than that of the block above. A merge can leave
   * gaps, which are corrected when reading. Nobody repairs them in the document unasked.
   */
  indent: number;
  node: Node;
}

/** Blocks `from` to before `to`, by index. */
export interface Run {
  from: number;
  to: number;
}

export const storedIndent = (node: Node): number => readIndent(node.attrs["indent"]);

export function readBlocks(doc: Node): FlatBlock[] {
  let above = -1;
  const blocks: FlatBlock[] = [];
  doc.forEach((node, pos, index) => {
    const indent = Math.min(storedIndent(node), above + 1);
    blocks.push({ index, pos, end: pos + node.nodeSize, indent, node });
    above = indent;
  });
  return blocks;
}

export const isTextBlock = (node: Node): boolean => node.type.name === "textBlock";

/** The id of a block. One that holds a text that is no id has none. */
export const idOf = (node: Node): BlockId | null => readId(node.attrs["id"]);

/** Index of the block that holds `pos`, or of the last one. -1 on an empty page. */
export const indexAt = (doc: Node, pos: number): number =>
  Math.min(doc.resolve(pos).index(0), doc.childCount - 1);

/** Index just after the last descendant of the block at `index`. */
export function subtreeEnd(blocks: readonly FlatBlock[], index: number): number {
  const base = blocks[index]?.indent ?? 0;
  let end = index + 1;
  while ((blocks[end]?.indent ?? -1) > base) end++;
  return end;
}

/** The sibling before the block at `index`, or null for a first child. */
export function previousSibling(blocks: readonly FlatBlock[], index: number): FlatBlock | null {
  const base = blocks[index]?.indent ?? 0;
  const above = blocks.slice(0, Math.max(index, 0)).findLast((block) => block.indent <= base);
  return above?.indent === base ? above : null;
}

/** The blocks the selection touches. */
export function touchedRun({ doc, selection }: EditorState): Run {
  const from = Math.max(indexAt(doc, selection.from), 0);
  // A selection that ends at the start of a block does not touch it.
  const last = indexAt(doc, Math.max(selection.from, selection.to - 1));
  return { from, to: Math.max(from, last) + 1 };
}

/** The run, and everything below the blocks in it. */
export function withChildren(blocks: readonly FlatBlock[], { from, to }: Run): Run {
  let end = from;
  while (end < to && end < blocks.length) end = subtreeEnd(blocks, end);
  return { from, to: end };
}
