import * as Y from "yjs";

import { both, type Edit, nothing, type Parts } from "./edits";
import type { Joined } from "./joinTexts";
import type { DeleteSet } from "./lostContent";
import type { Copy, PutBack } from "./rescue";
import { type Span, SpanSet } from "./spans";

/** What an undo or a redo reverts. */
interface Entry {
  insertions: DeleteSet;
  deletions: DeleteSet;
}

/** What is known of an entry of one of the two stacks. */
interface Known {
  edit: Edit;
  /** What the step that made the entry revived, if that was an undo or a redo. */
  revived: Parts;
}

/** What each entry was meant to do. It passes from one stack to the other. */
export class Edits {
  private readonly known = new WeakMap<object, Known>();

  get(entry: object | null): Known {
    return (
      (entry && this.known.get(entry)) ?? {
        edit: { added: nothing(), removed: nothing() },
        revived: nothing(),
      }
    );
  }

  set(entry: object, known: Known): void {
    this.known.set(entry, known);
  }

  /** Yjs makes one entry of edits that follow each other quickly. */
  extend(entry: object, { added, removed }: Edit): void {
    const { edit, revived } = this.get(entry);
    this.set(entry, {
      edit: { added: both(edit.added, added), removed: both(edit.removed, removed) },
      revived,
    });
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
    if (blocks.length > 0)
      edits.extend(entry, { added: { text: [], blocks: new Set(blocks) }, removed: nothing() });
  }
}
