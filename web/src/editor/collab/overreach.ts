import * as Y from "yjs";

import { sizeOfAll } from "./inlinePieces";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";
import type { Undone } from "./unrestored";

interface Range {
  clock: number;
  len: number;
}

function addTo(set: DeleteSet, client: number, range: Range): void {
  set.clients.set(client, [...(set.clients.get(client) ?? []), range]);
}

/** What stands for these characters now: undo and redo write restored text under new ids. */
function currentIds({ store }: Y.Doc, { clients }: DeleteSet): DeleteSet {
  const current = Y.createDeleteSet();
  const open = Array.from(clients).flatMap(([client, ranges]) =>
    ranges.map(({ clock, len }) => ({ client, clock, len })),
  );
  for (let range = open.pop(); range; range = open.pop()) {
    const { client, clock, len } = range;
    const struct = Y.getItem(store, Y.createID(client, clock));
    const within = clock - struct.id.clock;
    const size = Math.min(len, struct.length - within);
    const redone = struct instanceof Y.Item ? struct.redone : null;
    if (redone) open.push({ client: redone.client, clock: redone.clock + within, len: size });
    else addTo(current, client, { clock, len: size });
    if (size < len) open.push({ client, clock: clock + size, len: len - size });
  }
  return Y.mergeDeleteSets([current]);
}

/**
 * Text that an undo deleted although it belongs to another edit. Yjs keeps restored text in one item
 * with its neighbours, and deletes that item from the first character to revert to its end. So the
 * undo takes along what somebody else had typed there before the text was restored.
 */
export const collectOverreach = (
  transaction: Y.Transaction,
  fragment: Y.XmlFragment,
  { insertions }: Undone,
): LostRun[] =>
  collectLostContent({
    transaction,
    fragment,
    explicit: currentIds(transaction.doc, insertions),
    isOurs: () => true,
  });

/** What is left of a range without the characters of a piece. */
function cut(range: Range, { clock, len }: Range): Range[] {
  const [end, holeEnd] = [range.clock + range.len, clock + len];
  if (holeEnd <= range.clock || clock >= end) return [range];
  return [
    { clock: range.clock, len: clock - range.clock },
    { clock: holeEnd, len: end - holeEnd },
  ].filter(({ len: left }) => left > 0);
}

/** The set without the text of the runs, so that it is not restored a second time. */
export function without(set: DeleteSet, runs: readonly LostRun[]): DeleteSet {
  const rest = Y.createDeleteSet();
  for (const [client, ranges] of set.clients) {
    const holes = runs
      .filter((run) => run.client === client)
      .flatMap(({ pieces }) => pieces)
      .map(({ clock, piece }) => ({ clock, len: sizeOfAll([piece]) }));
    const left = holes.reduce((all, hole) => all.flatMap((range) => cut(range, hole)), ranges);
    for (const range of left) addTo(rest, client, range);
  }
  return rest;
}
