import * as Y from "yjs";

import { contentOf, deletedItems, isAlive, isContent, wasThereBefore } from "./changes";
import { everythingIn } from "./inlinePieces";
import { containerOf, type DeleteSet } from "./lostContent";
import { type Span, SpanSet, spansOf } from "./spans";

/** So long after a text is stored somebody may write a change without having got it, in milliseconds. */
const ON_ITS_WAY = 3000;

/** An update of others, as far as it tells what its author knew. */
export interface Told {
  authors: ReadonlySet<number>;
  named: DeleteSet;
  /** The first letter of this client that nothing in the update refers to. All before it were known. */
  knows: number;
}

/** Everything that an update refers to of this client has arrived at its author, and all before that. */
export function knownBy(
  { structs, ds }: ReturnType<typeof Y.decodeUpdate>,
  client: number,
): number {
  const referred = structs.flatMap((one) =>
    one instanceof Y.Item ? [one.origin, one.rightOrigin] : [],
  );
  const clocks = referred.map((id) => (id?.client === client ? id.clock + 1 : 0));
  const deleted = (ds.clients.get(client) ?? []).map(({ clock, len }) => clock + len);
  return [...clocks, ...deleted].reduce((most, clock) => Math.max(most, clock), 0);
}

/**
 * What of its own text this client knows others to have. A change does not say what its author knew. But whoever
 * deletes a letter has got all that was written before it, and nobody has what is not stored.
 */
export class Knowledge {
  private readonly client: number;
  private readonly now: () => number;
  private readonly known = new Map<number, number>();
  /** How far this client had written at each of its changes, by their number. */
  private written: { change: number; clock: number }[] = [];
  /** How far it was stored, and since when. */
  private stored: { clock: number; at: number }[] = [];

  constructor(client: number, now: () => number) {
    this.client = client;
    this.now = now;
  }

  /** This client has made its change with this number. */
  wrote(change: number, clock: number): void {
    this.written.push({ change, clock });
  }

  /** So many of its changes are stored. */
  forget(changes: number): void {
    const done = this.written.filter(({ change }) => change <= changes).at(-1);
    if (!done) return;
    this.written = this.written.filter(({ change }) => change > changes);
    const now = this.now();
    // Of those that everybody has by now, the last one says it all.
    const old = this.stored.findLastIndex(({ at }) => now - at > ON_ITS_WAY);
    this.stored = [...this.stored.slice(Math.max(old, 0)), { clock: done.clock, at: now }];
  }

  hear(told: readonly Told[]): void {
    for (const { authors, knows } of told) {
      const [author, ...others] = authors;
      // One that says all that anybody has done says nothing of one of them.
      if (author === undefined || others.length > 0) continue;
      this.known.set(author, Math.max(this.known.get(author) ?? 0, knows));
    }
  }

  /** Whether the author of this change can have written it without a letter of this client. */
  maybeUnknown({ authors }: Told, clock: number): boolean {
    return [...authors].every((author) => clock >= (this.known.get(author) ?? 0));
  }

  /** Nobody else had it. */
  isUnstored(clock: number): boolean {
    return clock >= (this.stored.at(-1)?.clock ?? 0);
  }

  /** It may not have arrived everywhere. */
  isOnItsWay(clock: number): boolean {
    const now = this.now();
    return clock >= (this.stored.findLast(({ at }) => now - at > ON_ITS_WAY)?.clock ?? 0);
  }

  isOwn({ client }: Y.ID): boolean {
    return client === this.client;
  }
}

/** The end of a line, something that stays there, or what one of the others has taken away. */
type Side = "end" | "stays" | Taken;

/** An update with all that it has taken away. */
interface Taken {
  of: Told;
  named: SpanSet;
}

/** Text of this client that stands together, with what is on both sides of it. */
interface Group {
  items: Y.Item[];
  left: Side;
  right: Side;
}

function* groupsIn(
  holder: Y.XmlElement,
  transaction: Y.Transaction,
  told: readonly Taken[],
  isLoose: (item: Y.Item) => boolean,
): Generator<Group> {
  let open: Group = { items: [], left: "end", right: "end" };
  const end = (side: Side): Group => {
    const group = { ...open, right: side };
    open = { items: [], left: side, right: "end" };
    return group;
  };
  for (const { item } of everythingIn(holder)) {
    // What came with the change, and what had gone before it, is not what its author saw there.
    if (!wasThereBefore(transaction, item)) continue;
    if (isAlive(item) && isLoose(item)) {
      open.items.push(item);
      continue;
    }
    const [span] = contentOf([item]);
    const by = span && told.find(({ named }) => named.has(span));
    if (isAlive(item)) yield end("stays");
    else if (by) yield end(by);
  }
  yield end("end");
}

/** Whether somebody typed that next to what has gone. It can have come there by chance, when more than one was moved. */
const wasTypedBeside = (items: readonly Y.Item[], side: Side): boolean =>
  typeof side === "object" &&
  items.some(({ origin, rightOrigin }) =>
    [origin, rightOrigin].some(
      (id) => id !== null && side.named.has({ client: id.client, clock: id.clock, len: 1 }),
    ),
  );

/** Whether what was beside it has gone from there without it. */
function isLeftBehind({ items, left, right }: Group, knowledge: Knowledge): boolean {
  const [first] = items;
  if (!first || left === "stays" || right === "stays") return false;
  if (!wasTypedBeside(items, left) && !wasTypedBeside(items, right)) return false;
  // At the end of a line it can also be what they have left there.
  if (right === "end") return knowledge.isOnItsWay(first.id.clock);
  return left !== "end" || knowledge.isUnstored(first.id.clock);
}

/** The blocks and cells that are still there, and out of which something has gone. */
function tornIn(transaction: Y.Transaction): Set<Y.XmlElement> {
  const gone = deletedItems(transaction, transaction.deleteSet).filter(isContent);
  const holders = gone.map(containerOf).filter((holder) => holder?._item?.deleted === false);
  return new Set(holders.filter((holder) => holder !== null));
}

function leftBehindIn(
  holder: Y.XmlElement,
  transaction: Y.Transaction,
  told: readonly Taken[],
  knowledge: Knowledge,
): Span[] {
  const items = Array.from(everythingIn(holder), ({ item }) => item);
  const spans = contentOf(items);
  const by = told.filter(({ named }) => spans.some((span) => named.has(span)));
  const isLoose = ({ id }: Y.Item) =>
    knowledge.isOwn(id) && by.every(({ of }) => knowledge.maybeUnknown(of, id.clock));
  // With nothing else in it, it is a line of its own already. An undo leaves it so, and its redo needs the block.
  if (!items.some((item) => isAlive(item) && !isLoose(item))) return [];
  const groups = [...groupsIn(holder, transaction, by, isLoose)];
  return groups
    .filter((group) => isLeftBehind(group, knowledge))
    .flatMap((group) => contentOf(group.items));
}

/**
 * Text of this client that is alive, and that a change of others has left behind: whoever splits a line, or puts a
 * page link into it, takes the rest of it away and writes it again somewhere else. What somebody types into that
 * rest at the same moment stays where it was, and stands in the middle of something else then.
 *
 * Only what the others may not have known of: what they did know, they have left there on purpose.
 */
export function strandedIn(
  transaction: Y.Transaction,
  told: readonly Told[],
  knowledge: Knowledge,
): Map<Y.XmlElement, SpanSet> {
  const taken = told.map((of) => ({ of, named: new SpanSet(spansOf(of.named)) }));
  const found = new Map<Y.XmlElement, SpanSet>();
  for (const holder of tornIn(transaction)) {
    const spans = leftBehindIn(holder, transaction, taken, knowledge);
    if (spans.length > 0) found.set(holder, new SpanSet(spans));
  }
  return found;
}
