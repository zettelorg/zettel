import type { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";
import type * as Y from "yjs";

import type { BlockId } from "@/api/types";

import { idOf } from "../flat/model";
import { aroundWrites } from "./binding";
import { originalId } from "../schema/ids";
import { blockId, blocksOf } from "./blocks";
import { addedItems, contentOf, deletedItems, isAddedBy, isAlive, wasThereBefore } from "./changes";
import type { Lineage } from "./lineage";
import { blocksWith, Layout } from "./layout";
import { Origins } from "./origins";
import { partOf, type Span, SpanSet } from "./spans";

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
