import * as Y from "yjs";

import { both, nothing, type Parts } from "./edits";
import type { Joined } from "./joinTexts";
import type { DeleteSet } from "./lostContent";
import type { Copy, PutBack } from "./rescue";
import { type Span, SpanSet } from "./spans";

/** What an undo or a redo reverts. */
export interface Entry {
  insertions: DeleteSet;
  deletions: DeleteSet;
}

/** What is known of an entry of one of the two stacks. */
interface Known {
  /** What the edit had added to the page. An undo takes that back. */
  added: Parts;
  /**
   * What the undo or the redo that made the entry has brought back. The step that reverts it takes that
   * away again, and nothing else: the page is then as it was before.
   */
  revived: Parts;
}

/** What each entry was meant to do. It passes from one stack to the other. */
export class Edits {
  private readonly known = new WeakMap<object, Known>();

  get(entry: object | null): Known {
    return (entry && this.known.get(entry)) ?? { added: nothing(), revived: nothing() };
  }

  set(entry: object, known: Known): void {
    this.known.set(entry, known);
  }

  /** Yjs makes one entry of edits that follow each other quickly. */
  extend(entry: object, added: Parts): void {
    const known = this.get(entry);
    this.set(entry, { ...known, added: both(known.added, added) });
  }
}

/** What of a copy belongs to the edit that made these insertions. */
function ownPart(insertions: DeleteSet, client: number, { original, written }: Copy) {
  const [from, length] = original;
  const [to, size] = written;
  return (insertions.clients.get(client) ?? []).flatMap(({ clock, len }) => {
    const start = Math.max(clock, from);
    const end = Math.min(clock + len, from + length);
    if (start >= end) return [];
    return [
      length === size ? { clock: to + start - from, len: end - start } : { clock: to, len: size },
    ];
  });
}

/** Text that this client wrote again. */
type Again = Pick<PutBack, "copies" | "around" | "block">;

/** The part of what was joined that this client had typed. */
export const ownJoined = (joined: readonly Joined[], own: number): Again => ({
  copies: joined
    .flatMap(({ copies }) => copies)
    .flatMap(({ from: { client, clock, len }, to }) =>
      client === own ? [{ original: [clock, len], written: [to.clock, len] }] : [],
    ),
  around: [],
  block: null,
});

/**
 * An entry that reverts a step. Yjs makes them itself, but not when all that a step did was in blocks
 * that are gone. The next step would then revert an older edit.
 */
export function entryFor({ doc, beforeState, afterState, deleteSet }: Y.Transaction) {
  const client = doc.clientID;
  const clock = beforeState.get(client) ?? 0;
  const own = { client, clock, len: (afterState.get(client) ?? 0) - clock };
  return {
    insertions: new SpanSet([own]).toDeleteSet(),
    deletions: deleteSet,
    meta: new Map<unknown, unknown>(),
  };
}

const plus = (set: DeleteSet, spans: readonly Span[]): DeleteSet =>
  spans.length === 0 ? set : Y.mergeDeleteSets([set, new SpanSet(spans).toDeleteSet()]);

/** Texts that were joined because of an undo come apart again when that is undone. */
export function include(entry: Entry, joined: readonly Joined[]): void {
  const copies = joined.flatMap((one) => one.copies);
  const gone = [...joined.map(({ emptied }) => emptied), ...copies.map(({ from }) => from)];
  entry.insertions = plus(
    entry.insertions,
    copies.map(({ to }) => to),
  );
  entry.deletions = plus(entry.deletions, gone);
}

/**
 * Makes text that was put back part of the edits it first came from. Reverting one of them then takes
 * its text away again, together with whatever else belongs to it, and no other edit does.
 */
export function adopt(
  stack: readonly Entry[],
  client: number,
  again: readonly Again[],
  edits: Edits,
): void {
  for (const entry of stack) {
    const own = again.map(({ copies, around, block }) => ({
      parts: [...copies, ...around].flatMap((copy) => ownPart(entry.insertions, client, copy)),
      block,
    }));
    const parts = own.flatMap((one) => one.parts);
    // Yjs cannot read a set with an empty list in it.
    if (parts.length === 0) continue;
    const added = Y.createDeleteSet();
    added.clients.set(client, parts);
    entry.insertions = Y.mergeDeleteSets([entry.insertions, added]);
    const blocks = own.flatMap((one) => (one.block && one.parts.length > 0 ? [one.block] : []));
    edits.extend(entry, { text: [], blocks: new Set(blocks) });
  }
}
