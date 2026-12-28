import type { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";
import * as Y from "yjs";

import type { BlockId } from "@/api/types";

import { idOf } from "../flat/model";
import { aroundWrites } from "./binding";
import { originalId } from "../schema/ids";
import { blockId, blocksOf } from "./blocks";
import {
  addedItems,
  contentOf,
  deletedItems,
  isAddedBy,
  isAlive,
  spansIn,
  wasThereBefore,
} from "./changes";
import type { Lineage } from "./lineage";
import { leavesOf, Origins } from "./origins";
import { firstNot, partOf, sideBySide, type Span, SpanSet } from "./spans";

/** Parts of a page: text, by where it was written, and blocks, by their names. */
export interface Parts {
  text: Span[];
  blocks: Set<BlockId>;
}

export const nothing = (): Parts => ({ text: [], blocks: new Set() });

export const noMeaning = (): Meaning => ({ added: nothing(), removed: nothing(), discarded: [] });

export const both = (one: Parts, other: Parts): Parts => ({
  text: [...one.text, ...other.text],
  blocks: new Set([...one.blocks, ...other.blocks]),
});

/** What somebody meant with an edit. All else that it writes was there before, and is there after it. */
export interface Meaning {
  added: Parts;
  removed: Parts;
  /** The part of the removed text of which the page showed nothing afterwards, not even a copy. */
  discarded: Span[];
}

/** An edit of the page that the binding has written to Yjs. */
export interface Write {
  /** What ProseMirror did, or nothing when that is not known. */
  changes: readonly Transaction[];
  page: Node;
  /** The blocks in Yjs before and after it. */
  before: Y.XmlElement[];
  after: Y.XmlElement[];
  /** The ids of the blocks before it. */
  ids: (BlockId | null)[];
}

/** Has to be the outermost extension around the writes, so that it sees what the others do to them. */
export const watchEdits = (learn: (write: Write) => void): Extension =>
  aroundWrites("watchEdits", (write, { page, body, changes }) => {
    const before = blocksOf(body);
    // The binding also writes when only the selection has changed, and then there are no steps.
    const ids = changes?.[0]?.before.children.map(idOf) ?? before.map(blockId);
    write();
    learn({ changes: changes ?? [], page, before, ids, after: blocksOf(body) });
  });

/** Text or an inline node, where it is on the page and what it is in Yjs. */
interface Piece {
  pos: number;
  span: Span;
}

type Counts = (item: Y.Item) => boolean;

/** The content of a page by its positions there, read block by block when it is asked for. */
class Layout {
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
function blocksWith(items: readonly Y.Item[], blocks: readonly Y.XmlElement[]): number[] {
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

/** What the edit wrote again, by what it was before and what it is now. */
function* rewritten(transaction: Y.Transaction, { changes, page, before, after }: Write) {
  const [first] = changes;
  const added = addedItems(transaction).filter(isAlive);
  if (!first || added.length === 0) return;
  const origins = new Origins(changes);
  const old = new Layout(first.before, before, (item) => wasThereBefore(transaction, item));
  const now = new Layout(page, after, isAlive);
  for (const { pos, span } of blocksWith(added, after).flatMap((index) => now.in(index))) {
    if (!isAddedBy(transaction, span)) continue;
    for (const { at, len, from } of origins.of(pos, span.len)) {
      for (const { pos: was, span: source } of old.within(from, len)) {
        yield { from: source, to: partOf(span, at - pos + was - from, source.len) };
      }
    }
  }
}

type Ids = readonly (BlockId | null)[];

/** The names of the blocks that are in the first list, and not in the second one. */
function namesOnlyIn(ids: Ids, others: Ids): Set<BlockId> {
  const known = new Set(others);
  const own = ids.flatMap((id) => (id === null || known.has(id) ? [] : [originalId(id)]));
  const names = new Set(own.length > 0 ? others.map((id) => id && originalId(id)) : []);
  return new Set(own.filter((name) => !names.has(name)));
}

/**
 * Reads what somebody has added to the page and removed from it. ProseMirror has kept all the rest, and
 * Yjs has deleted it and written it again. So this also learns which text is a copy of which. Must run
 * in `afterTransaction`.
 */
export function readMeaning(transaction: Y.Transaction, write: Write, lineage: Lineage): Meaning {
  const deleted = contentOf(deletedItems(transaction, transaction.deleteSet));
  const [old, again] = [new SpanSet(deleted), new SpanSet([])];
  for (const { from, to } of rewritten(transaction, write)) {
    for (const part of old.within(from)) {
      const copy = partOf(to, part.clock - from.clock, part.len);
      lineage.add(part, copy);
      again.add(part);
      again.add(copy);
    }
  }
  const meant = (spans: readonly Span[]) => spans.flatMap((span) => [...again.without(span)]);
  const now = write.page.children.map(idOf);
  const removed = meant(deleted);
  return {
    added: {
      text: meant(contentOf(addedItems(transaction))),
      blocks: namesOnlyIn(now, write.ids),
    },
    removed: { text: removed, blocks: namesOnlyIn(write.ids, now) },
    discarded: lineage.missingOf(removed).map(({ span }) => span),
  };
}
