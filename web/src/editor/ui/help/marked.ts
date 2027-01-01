import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";

import type { Block } from "@/api/types";

import { type FlatBlock, readBlocks } from "../../flat/model";
import type { Range } from "../kept";
import { blockOf, lineOf } from "./fromPage";

/** What of the page a marked text is: what is sent of it, and what a suggestion takes the place of. */

/** A block of the page as far as it is marked. */
export interface Part extends Pick<FlatBlock, "node" | "pos" | "indent"> {
  /** What of its content is marked. A block without a line of its own, such as a table, is marked as a whole. */
  from: number;
  to: number;
}

export const endOf = ({ pos, node }: Pick<Part, "pos" | "node">): number => pos + node.nodeSize;

export function partsIn(doc: Node, { from, to }: Range): Part[] {
  return readBlocks(doc)
    .filter(({ pos, end }) => end > from && pos < to)
    .map(({ node, pos, indent }) => {
      const { size } = node.content;
      const inside = (at: number) => Math.max(0, Math.min(at - pos - 1, size));
      const isLine = node.inlineContent;
      return {
        node,
        pos,
        indent,
        from: isLine ? inside(from) : 0,
        to: isLine ? inside(to) : size,
      };
    });
}

/** Whether the range is in one line of a table: then that line is all that is changed. */
export function isInCell(doc: Node, { from, to }: Range): boolean {
  const $from = doc.resolve(from);
  return $from.depth > 1 && $from.sameParent(doc.resolve(to));
}

/**
 * The indents as they are sent: the first block stands at the edge, and none is deeper than one step below the one
 * above it. The server reads them so, and answers in the same way.
 */
export function sentIndents(indents: readonly number[]): number[] {
  let edge = indents[0] ?? 0;
  return indents.map((indent) => {
    edge = Math.min(edge, indent);
    return indent - edge;
  });
}

/** The marked text as blocks, of the first and the last one what is marked. A line of a table is a paragraph. */
export function blocksIn({ doc }: EditorState, range: Range): Block[] {
  if (isInCell(doc, range)) {
    const [$from, $to] = [doc.resolve(range.from), doc.resolve(range.to)];
    const text = lineOf($from.parent.cut($from.parentOffset, $to.parentOffset));
    return [{ id: null, indent: 0, content: { type: "paragraph", text } }];
  }
  const sent = partsIn(doc, range).flatMap(({ node, indent, from, to }) => {
    const part = node.inlineContent ? node.cut(from, to) : node;
    return blockOf(part).map((block) => ({ ...block, indent }));
  });
  const indents = sentIndents(sent.map(({ indent }) => indent));
  return sent.map((block, n) => ({ ...block, indent: indents[n] ?? 0 }));
}

/** Where the words in the range begin and end. The space around them is no text to change, and stays. */
export function wordsIn(doc: Node, { from, to }: Range): Range | null {
  const words: Range[] = [];
  const found = (start: number, end: number) => {
    words.push({ from: start, to: end });
  };
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.isText) {
      const start = Math.max(from, pos);
      const text = (node.text ?? "").slice(start - pos, to - pos);
      const said = text.trim();
      const at = start + text.indexOf(said);
      if (said !== "") found(at, at + said.length);
    } else if (node.isInline && node.type.name !== "hardBreak") found(pos, pos + node.nodeSize);
  });
  const [first, last] = [words[0], words.at(-1)];
  return first && last ? { from: first.from, to: last.to } : null;
}

/**
 * The range with all of a table that it begins or ends in, unless it is in one line of that: a table goes along as a
 * whole, so all of it is marked, and stands out before anything is sent.
 */
export function withTables(doc: Node, range: Range): Range {
  if (isInCell(doc, range)) return range;
  const parts = partsIn(doc, range);
  const wordsOf = (part: Part | undefined) =>
    part && !part.node.inlineContent ? wordsIn(doc, { from: part.pos, to: endOf(part) }) : null;
  return {
    from: wordsOf(parts[0])?.from ?? range.from,
    to: wordsOf(parts.at(-1))?.to ?? range.to,
  };
}
