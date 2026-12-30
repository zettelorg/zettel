import * as Y from "yjs";

import { rescuedBy } from "../schema/ids";
import { elementIn } from "./blocks";
import { charactersOf, sizeOf } from "./characters";
import {
  addedBlocks,
  deletedItems,
  hasChanged,
  isAddedBy,
  isAlive,
  spansIn,
  type Struct,
  wasThereBefore,
} from "./changes";
import { everythingIn, inCode, lastAttributes, nameOf, nodeUnit } from "./inlinePieces";
import type { Copied, Lineage } from "./lineage";
import { containerOf } from "./lostContent";
import { addedByOthers, blockAround, restOf, restoredBy, type Run, runsIn, runsOf } from "./runs";
import { knownBy, type Told } from "./stranded";
import { itemsIn, linksTo, type Span, SpanSet, spansOf } from "./spans";

/** A whole character, or an inline node, as itself or as a part of the address that stands for it. */
interface Letter {
  text: string;
  spans: Span[];
}

/** What a block says, without what `counts` leaves out. */
function lettersOf(block: Y.XmlElement, isCode: boolean, counts: SpanSet): Letter[] {
  const units = [...everythingIn(block)].flatMap(({ item, ...written }): Letter[] => {
    const { client, clock } = item.id;
    if (written.node === null) {
      const units = written.text.split("");
      return units.map((text, at) => ({ text, spans: [{ client, clock: clock + at, len: 1 }] }));
    }
    const unit = nodeUnit(written.node.nodeName, lastAttributes(written.node));
    const parts = isCode ? inCode([unit]) : [unit];
    return parts.map((text) => ({ text, spans: [{ client, clock, len: 1 }] }));
  });
  const counted = units.filter(({ spans }) => spans.every((span) => counts.has(span)));
  let next = 0;
  return charactersOf(counted.map(({ text }) => text)).map((text) => {
    const own = counted.slice(next, (next += sizeOf([text])));
    return { text, spans: own.flatMap(({ spans }) => spans) };
  });
}

const isInCode = (one: Y.XmlElement, other: Y.XmlElement): boolean =>
  [one, other].some(({ nodeName }) => nodeName === "codeBlock");

/** What both begin with, and what both end with behind that. */
function inBoth(old: readonly Letter[], now: readonly Letter[]): [Letter, Letter][] {
  const pairs: [Letter, Letter][] = [];
  const most = Math.min(old.length, now.length);
  const add = (one: Letter | undefined, other: Letter | undefined): boolean => {
    if (one === undefined || other === undefined) return false;
    if (one.text === other.text) pairs.push([one, other]);
    return one.text === other.text;
  };
  let start = 0;
  while (start < most && add(old[start], now[start])) start++;
  let end = 1;
  while (end <= most - start && add(old.at(-end), now.at(-end))) end++;
  return pairs;
}

const partOf = ({ client, clock }: Y.ID): Span => ({ client, clock, len: 1 });

const isCopy = ({ span, root }: Copied): boolean =>
  span.client !== root.client || span.clock !== root.clock;

/** An update of somebody else: whose it is, what they deleted with it, and what they knew. */
export type Heard = Told;

/**
 * Several can come at once. The bytes of each are those that its author made, or the server has sent the
 * whole page, which is by everybody. One that only deletes does not say whose it is.
 */
export function readHeard(update: Uint8Array, client: number): Heard {
  const read = Y.decodeUpdate(update);
  const authors = new Set(read.structs.map(({ id }) => id.client));
  return { authors, named: read.ds, knows: knownBy(read, client) };
}

/** What each of them has deleted. Those of whom the same can be said share it. */
function seenIn(heard: readonly Heard[]): Map<number, SpanSet> {
  const shared = new Map<string, SpanSet>();
  const authors = new Set(heard.flatMap((one) => [...one.authors]));
  return new Map(
    Array.from(authors, (author) => {
      const own = heard.filter((one) => one.authors.has(author));
      const key = own.map((one) => heard.indexOf(one)).join(" ");
      const seen = shared.get(key) ?? new SpanSet(own.flatMap(({ named }) => spansOf(named)));
      shared.set(key, seen);
      return [author, seen];
    }),
  );
}

/** What one of the others has taken away and written with the same change. */
interface Moves {
  author: number;
  added: ReadonlySet<Y.Item>;
  taken: readonly Y.Item[];
}

/** A block that is gone, and what was in it at the end. */
interface Gone {
  block: Y.XmlElement;
  said: SpanSet;
}

/**
 * Finds out which text of others is a copy of what was there. Nothing in Yjs says so, but the update names
 * what they deleted with the same change, and the text is the same. Whoever moves a block or turns it
 * into code writes a new one with its name, and their update names all that they saw in the old one. It
 * does not say which character is which, but both have the same text, apart from what else was done to
 * it at the same time. When they bring a block back they name nothing, and then all of it has to agree.
 *
 * A copy that is not recognised is taken for new text. That costs nothing but a text that is there
 * twice, and a wrong match would cost a text. So where in doubt, it is none, and one text explains
 * one copy: whoever moves a line and types the same somewhere else has written it once more.
 */
export class Received {
  private readonly body: Y.XmlFragment;
  private readonly lineage: Lineage;
  /** By name, in the order in which they went. */
  private readonly gone = new Map<string, Gone[]>();
  /** All that others have deleted so far. */
  private readonly deleted = new SpanSet([]);
  /** Of what a copy is known already, from this change and from all so far. */
  private explained = new SpanSet([]);
  private readonly everExplained = new SpanSet([]);

  constructor(body: Y.XmlFragment, lineage: Lineage) {
    this.body = body;
    this.lineage = lineage;
  }

  /**
   * Must be called in `afterTransaction` for every change, before anybody repairs it. `heard`: the
   * updates of others that it brought.
   */
  observe(transaction: Y.Transaction, heard: readonly Heard[]): void {
    if (hasChanged(transaction, this.body)) this.noteGone(transaction);
    if (transaction.local) return;
    const named = heard.flatMap((one) => spansOf(one.named));
    const all = new SpanSet(named);
    // It can be gone here already, with a move or an undo, or because of somebody else.
    const isTheirs = this.isEverything(all) ? this.isNews : () => true;
    const taken = deletedItems(transaction, all.toDeleteSet()).filter(
      (item) => !isAddedBy(transaction, item.id) && isTheirs(item),
    );
    const seenBy = seenIn(heard);
    // What they had in a block can be less than what was there.
    for (const { named: own } of heard) {
      const seen = new SpanSet(spansOf(own));
      const isOwn = ({ id }: Y.Item) => seen.has(partOf(id));
      this.note(taken.filter(isOwn), () => seen);
    }
    this.explained = new SpanSet([]);
    const added = addedBlocks(transaction, this.body);
    const isKnown = (block: Y.XmlElement) => this.gone.has(nameOf(block) ?? "");
    this.learnRestored(transaction, all);
    // A name says more than a text, so these come first.
    for (const block of added.filter(isKnown)) {
      this.learn(block, seenBy.get(block._item?.id.client ?? 0) ?? new SpanSet([]));
    }
    const moves = this.movesIn(transaction, taken, seenBy);
    // What was lost on its way here, as it can have been put back in a block with a name of its own.
    for (const move of moves) {
      this.learnMoves(move, ({ id, deleted }) => deleted && !all.has(partOf(id)));
    }
    for (const block of added) if (!isKnown(block)) this.learnPutBack(block);
    for (const move of moves) this.learnMoves(move, isAlive);
    for (const span of named) this.deleted.add(span);
  }

  /** What each of the others has taken away and written, if there is something of both. */
  private movesIn(
    transaction: Y.Transaction,
    taken: readonly Y.Item[],
    seenBy: ReadonlyMap<number, SpanSet>,
  ): Moves[] {
    return addedByOthers(transaction).map(([author, added]) => {
      const seen = seenBy.get(author);
      const own = taken.filter(({ id }) => seen?.has(partOf(id)) === true);
      return { author, added: new Set(added), taken: own };
    });
  }

  /** Whoever was away gets the whole page, and that names whatever anybody has ever deleted. */
  private isEverything(seen: SpanSet): boolean {
    return this.deleted.spans().every((span) => seen.covers(span));
  }

  private readonly isNews = ({ id }: Y.Item): boolean => !this.deleted.has(partOf(id));

  private noteGone(transaction: Y.Transaction): void {
    const wasThere = (item: Y.Item) => wasThereBefore(transaction, item);
    const gone = deletedItems(transaction, transaction.deleteSet).filter(wasThere);
    this.note(gone, (block) => new SpanSet(spansIn(block, wasThere)));
  }

  private note(items: readonly Y.Item[], said: (block: Y.XmlElement) => SpanSet): void {
    for (const item of items) {
      const block = item.parent === this.body ? elementIn(item) : null;
      const name = block && nameOf(block);
      if (!block || !name) continue;
      this.gone.set(name, [...(this.gone.get(name) ?? []), { block, said: said(block) }]);
    }
  }

  /**
   * Whoever splits or joins blocks, puts a page link into one, or cuts words and pastes them, deletes
   * some text and writes the same somewhere else. Only the whole of it counts: a letter is everywhere.
   */
  private learnMoves(
    { author, added, taken: items }: Moves,
    counts: (item: Y.Item) => boolean,
  ): void {
    const isNew = (item: Y.Item) => added.has(item) && counts(item);
    const known = new Set(items);
    const isTaken = (item: Y.Item) => known.has(item);
    // What others have typed in the middle of a text parts it here, and its mover may not have known of it.
    const isTheirs = ({ id, deleted }: Struct) => !deleted && id.client === author;
    const runs = [...runsOf(items, isTaken), ...runsOf(items, isTaken, isTheirs)];
    const isFree = (spans: readonly Span[]) => !spans.some((span) => this.explained.has(span));
    const taken = new Map<string, Span[][]>();
    // Of two that say the same, first the one that is nowhere else.
    const isElsewhere = ({ spans }: Run) => Number(this.lineage.missingOf(spans).length === 0);
    for (const { text, spans } of runs.toSorted((a, b) => isElsewhere(a) - isElsewhere(b)))
      taken.set(text, [...(taken.get(text) ?? []), spans]);
    for (const { text, spans, holder } of runsOf([...added], isNew)) {
      // It must not use up what another one is a copy of.
      if (this.isKnown(spans)) continue;
      const from =
        taken.get(text)?.find(isFree) ?? this.lostWith(holder, text, spans) ?? restOf(runs, text);
      if (from && isFree(from)) this.add(from, spans);
    }
  }

  /**
   * The same text of the same person that was lost with a block of that name. Nobody had deleted it, so
   * its author has put it back.
   */
  private lostWith(holder: Y.XmlElement, text: string, spans: readonly Span[]): Span[] | undefined {
    const author = spans[0]?.client;
    const isLost = ({ id, deleted }: Y.Item) =>
      deleted &&
      id.client === author &&
      !this.deleted.has(partOf(id)) &&
      !this.everExplained.has(partOf(id));
    const gone = this.gone.get(nameOf(blockAround(holder)) ?? "") ?? [];
    const runs = gone.flatMap(({ block }) => runsIn(block, isLost));
    // It can be gone itself when it comes.
    const isOther = (run: Run) => run.spans[0]?.clock !== spans[0]?.clock;
    return runs.find((run) => run.text === text && isOther(run))?.spans;
  }

  /**
   * An undo of others writes a text again right in front of the one that they had deleted. Somebody can
   * also type something there, so it has to be all of what was deleted, and known to them as that.
   */
  private learnRestored(transaction: Y.Transaction, seen: SpanSet): void {
    for (const { text, spans, before } of restoredBy(
      addedByOthers(transaction).flatMap(([, added]) => added),
    )) {
      const { id, length, content } = Y.getItem(transaction.doc.store, before);
      const isAll = content instanceof Y.ContentString && content.str === text;
      const from = { client: id.client, clock: id.clock, len: length };
      const isTheirs = this.deleted.has(from) || seen.has(from);
      if (isAll && isTheirs && id.clock === before.clock) this.add([from], spans);
    }
  }

  /** The name of a block that was made for lost text says whose that was, and where it began. */
  private learnPutBack(copy: Y.XmlElement): void {
    const [first, store] = [rescuedBy(nameOf(copy)), copy.doc?.store];
    if (!first || !store || first.clock >= Y.getState(store, first.client)) return;
    const item = Y.getItem(store, Y.createID(first.client, first.clock));
    const old = item instanceof Y.Item ? containerOf(item) : null;
    if (!old) return;
    const isCode = isInCode(old, copy);
    const own = new SpanSet(spansIn(old, ({ id }) => id.client === first.client));
    const isFirst = ({ spans }: Letter) => spans.some(({ clock }) => clock === first.clock);
    const all = lettersOf(old, isCode, own);
    const from = all.findIndex(isFirst);
    const before = from === -1 ? [] : all.slice(from);
    const now = lettersOf(copy, isCode, new SpanSet(spansIn(copy, isAlive)));
    const other = before.findIndex(({ text }, at) => text !== now[at]?.text);
    const same = before.slice(0, other === -1 ? before.length : other);
    this.link(same.map((letter, at) => [letter, now[at]] as const));
  }

  private link(pairs: readonly (readonly [Letter, Letter | undefined])[]): void {
    const { doc } = this.body;
    const isSeen = (span: Span) =>
      doc !== null && [...itemsIn(doc.store, span)].some(({ struct }) => isAlive(struct));
    for (const [from, to] of pairs) {
      // One that is gone again leaves the old one to others.
      if (to) this.add(from.spans, to.spans, to.spans.some(isSeen));
    }
  }

  private isKnown(spans: readonly Span[]): boolean {
    return spans.some((span) => [...this.lineage.rootsOf(span)].some(isCopy));
  }

  /** `isOnly`: whether nothing else can be a copy of the old text. */
  private add(old: readonly Span[], now: readonly Span[], isOnly = true): void {
    for (const { from, to } of linksTo(old, now)) {
      this.lineage.add(from, to);
      if (isOnly) this.explained.add(from);
      this.everExplained.add(from);
    }
  }

  private learn(copy: Y.XmlElement, seen: SpanSet): void {
    const known = this.gone.get(nameOf(copy) ?? "") ?? [];
    const pairsWith = ({ block, said }: Gone, counts: (item: Y.Item) => boolean) => {
      const isCode = isInCode(block, copy);
      const before = lettersOf(block, isCode, said);
      const now = lettersOf(copy, isCode, new SpanSet(spansIn(copy, counts)));
      return { pairs: inBoth(before, now), most: Math.max(before.length, now.length) };
    };
    const sees = ({ block }: Gone) => spansIn(block, () => true).some((span) => seen.has(span));
    const source = known.findLast(sees);
    if (!source) {
      const all = known.map((gone) => pairsWith(gone, isAlive));
      this.link(all.findLast(({ pairs, most }) => pairs.length === most)?.pairs ?? []);
      return;
    }
    // Some of it can be somewhere else again, also because of others. What is dead in the copy then still
    // says what the rest is.
    const old = { ...source, said: seen };
    const [now, ever] = [pairsWith(old, isAlive).pairs, pairsWith(old, () => true).pairs];
    this.link(ever.length > now.length ? ever : now);
  }
}
