import * as Y from "yjs";

import { sizeOfAll } from "./inlinePieces";
import { type Kin, type Lineage, overlap, type Span, withoutAll } from "./lineage";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";

/** What one undo or redo reverts. */
export interface Undone {
  insertions: DeleteSet;
  deletions: DeleteSet;
}

const spansOf = ({ clients }: DeleteSet): Span[] =>
  Array.from(clients).flatMap(([client, ranges]) =>
    ranges.map(({ clock, len }) => ({ client, clock, len })),
  );

function setOf(spans: readonly Span[]): DeleteSet {
  const set = Y.createDeleteSet();
  for (const { client, clock, len } of spans) {
    set.clients.set(client, [...(set.clients.get(client) ?? []), { clock, len }]);
  }
  return Y.mergeDeleteSets([set]);
}

/** The parts of a span by the Yjs items they are in. */
function* itemsIn(store: Y.Doc["store"], { client, clock, len }: Span) {
  for (let next = clock; next < clock + len;) {
    const struct = Y.getItem(store, Y.createID(client, next));
    const size = Math.min(clock + len, struct.id.clock + struct.length) - next;
    yield { struct, part: { client, clock: next, len: size } };
    next += size;
  }
}

/** What stands for these characters now: undo and redo write restored text under new ids. */
function currentSpans(store: Y.Doc["store"], spans: readonly Span[]): Span[] {
  const current: Span[] = [];
  const open = [...spans];
  for (let span = open.pop(); span; span = open.pop()) {
    for (const { struct, part } of itemsIn(store, span)) {
      const redone = struct instanceof Y.Item ? struct.redone : null;
      const clock = redone && redone.clock + part.clock - struct.id.clock;
      if (redone && clock !== null) open.push({ client: redone.client, clock, len: part.len });
      else current.push(part);
    }
  }
  return current;
}

/** The characters as a span of their own, by their number among those that were asked about. */
const numbers = ({ at, len }: Kin): Span => ({ client: 0, clock: at, len });

/**
 * Of what the undo took away, the copies that were the last of something the edit had not typed: a
 * split writes the second half again, and undoing it takes that copy away and restores the original.
 * When somebody has meanwhile deleted the block of the original, or had it written again, nothing can
 * be restored there.
 */
function lastCopies(undoing: Y.Transaction, undone: Undone, lineage: Lineage): Span[] {
  const { store } = undoing.doc;
  const removed = spansOf(undoing.deleteSet);
  const typed = spansOf(undone.insertions);
  const last: Span[] = [];
  const known: Span[] = [];
  const deleted = spansOf(undone.deletions).flatMap((span) =>
    withoutAll({ ...span, at: 0 }, typed),
  );
  for (const span of deleted.flatMap((one) => withoutAll(one, known))) {
    const kin = lineage.kinOf(span);
    known.push(...kin);
    const alive = kin.flatMap((one) =>
      [...itemsIn(store, one)].flatMap(({ struct, part }) =>
        struct.deleted ? [] : [{ ...part, at: one.at + part.clock - one.clock }],
      ),
    );
    const settled = alive.map(numbers);
    for (const one of kin) {
      for (const { from, end } of removed.flatMap((other) => overlap(one, other) ?? [])) {
        const gone = { client: 0, clock: one.at + from, len: end - from };
        for (const { clock, len } of withoutAll({ ...gone, at: 0 }, settled)) {
          last.push({ client: one.client, clock: one.clock + clock - one.at, len });
        }
        settled.push(gone);
      }
    }
  }
  return last;
}

/**
 * Text that an undo or a redo took away although it does not belong to the edit.
 *
 * Besides the last copies that is what others had typed: Yjs keeps restored text in one item with its
 * neighbours, and deletes that item from the first character to revert to its end.
 */
export function collectTaken(
  undoing: Y.Transaction,
  fragment: Y.XmlFragment,
  undone: Undone,
  lineage: Lineage,
): LostRun[] {
  lineage.observeUndo(undoing, undone.deletions);
  const kept = lastCopies(undoing, undone, lineage);
  const meant = currentSpans(undoing.doc.store, spansOf(undone.insertions));
  const explicit = meant.flatMap((span) => withoutAll({ ...span, at: 0 }, kept));
  return collectLostContent({
    transaction: undoing,
    fragment,
    explicit: setOf(explicit),
    isOurs: () => true,
  });
}

/** The set without the text of the runs, so that it is not restored a second time. */
export function without(set: DeleteSet, runs: readonly LostRun[]): DeleteSet {
  const back = runs.flatMap(({ client, pieces }) =>
    client === null
      ? []
      : pieces.map(({ clock, piece }) => ({ client, clock, len: sizeOfAll([piece]) })),
  );
  return setOf(spansOf(set).flatMap((span) => withoutAll({ ...span, at: 0 }, back)));
}
