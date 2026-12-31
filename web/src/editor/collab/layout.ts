import type { Node } from "@tiptap/pm/model";
import * as Y from "yjs";

import { spansIn } from "./changes";
import { leavesOf } from "./origins";
import { firstNot, partOf, sideBySide, type Span } from "./spans";

/** Text or an inline node, where it is on the page and what it is in Yjs. */
export interface Piece {
  pos: number;
  span: Span;
}

type Counts = (item: Y.Item) => boolean;

/** The content of a page by its positions there, read block by block when it is asked for. */
export class Layout {
  private readonly page: Node;
  private readonly blocks: readonly Y.XmlElement[];
  private readonly counts: Counts;
  /** Where the blocks begin. */
  private readonly starts: number[] = [];
  private readonly known = new Map<number, Piece[]>();

  /** `blocks` say the same as the page, if only the items are read that `count`. */
  constructor(page: Node, blocks: readonly Y.XmlElement[], counts: Counts) {
    this.page = page;
    this.blocks = blocks;
    this.counts = counts;
    page.forEach((_node, pos) => this.starts.push(pos));
  }

  /** What is in the block at an index. */
  in(index: number): Piece[] {
    const known = this.known.get(index) ?? this.read(index);
    this.known.set(index, known);
    return known;
  }

  /** What is in a range that lies within one block. */
  *within(pos: number, len: number): Generator<Piece> {
    const pieces = this.in(firstNot(this.starts, (start) => start <= pos) - 1);
    const first = firstNot(pieces, (one) => one.pos + one.span.len <= pos);
    for (let index = first; index < pieces.length; index++) {
      const one = pieces[index];
      if (!one || one.pos >= pos + len) return;
      const from = Math.max(one.pos, pos);
      const size = Math.min(one.pos + one.span.len, pos + len) - from;
      yield { pos: from, span: partOf(one.span, from - one.pos, size) };
    }
  }

  private read(index: number): Piece[] {
    const [block, start] = [this.blocks[index], this.starts[index]];
    if (!block || start === undefined) return [];
    const leaves = leavesOf(this.page.child(index), start).map(({ node, pos }) => ({
      pos,
      len: node.nodeSize,
    }));
    return Array.from(
      sideBySide(leaves, spansIn(block, this.counts)),
      ({ one, at, other, otherAt, len }) => ({
        pos: one.pos + at,
        span: partOf(other, otherAt, len),
      }),
    );
  }
}

/** The index of each block that has one of the items in it. */
export function blocksWith(items: readonly Y.Item[], blocks: readonly Y.XmlElement[]): number[] {
  const parents = new Set<unknown>();
  for (const item of items) {
    let { parent } = item;
    while (parent instanceof Y.AbstractType && !parents.has(parent)) {
      parents.add(parent);
      parent = parent._item?.parent ?? null;
    }
  }
  return blocks.flatMap((block, index) => (parents.has(block) ? [index] : []));
}
