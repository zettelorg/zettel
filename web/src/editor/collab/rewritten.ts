import * as Y from "yjs";

import { deletedItems, isAddedBy, isAlive, type Struct } from "./changes";
import { TELLING } from "./beside";
import { commonUnits } from "./commonEnds";
import { everythingIn, nameOf } from "./inlinePieces";
import { Lineage } from "./lineage";
import type { Heard } from "./received";
import { addedByOthers, blockAround, restoredBy, type Run, runsOf } from "./runs";
import { sharedParts } from "./sharedParts";
import { linksTo, partOf, type Span, SpanSet, spansOf } from "./spans";

/** What one of the others has done with one change, or with several that came at once. */
interface Edit {
  written: readonly Y.Item[];
  /** What they have taken away: what was there before, and what they have written with the same change. */
  taken: readonly Y.Item[];
  /** Whether it is something that they have taken away. */
  isTaken: (item: Struct) => boolean;
  /** Whether it was on the page for them before that. It can be gone here. */
  saw: (item: Struct) => boolean;
}

const letterOf = ({ id }: Struct): Span => ({ client: id.client, clock: id.clock, len: 1 });

function byText(runs: readonly Run[]): Map<string, Run[]> {
  const groups = new Map<string, Run[]>();
  for (const run of runs) {
    const group = groups.get(run.text);
    if (group) group.push(run);
    else groups.set(run.text, [run]);
  }
  return groups;
}

/** How often each few letters stand in some texts. Read once for each length, however often it is asked. */
class Often {
  private readonly texts: readonly string[];
  private readonly counts = new Map<number, Map<string, number>>();

  constructor(texts: readonly string[]) {
    this.texts = texts;
  }

  of(text: string): number {
    const known = this.counts.get(text.length) ?? this.count(text.length);
    this.counts.set(text.length, known);
    return known.get(text) ?? 0;
  }

  private count(length: number): Map<string, number> {
    const counts = new Map<string, number>();
    for (const text of this.texts) {
      for (let at = 0; at + length <= text.length; at++) {
        const part = text.slice(at, at + length);
        counts.set(part, (counts.get(part) ?? 0) + 1);
      }
    }
    return counts;
  }
}

/** The runs that are the only one of a block, by the name of that. */
function onlyIn(runs: readonly Run[]): Map<string, Run | null> {
  const only = new Map<string, Run | null>();
  for (const run of runs) {
    const name = nameOf(blockAround(run.holder));
    if (name !== null) only.set(name, only.has(name) ? null : run);
  }
  return only;
}

/** Whether nothing stands behind it in its block or cell. */
function areAtEnd(runs: readonly Run[]): ReadonlySet<Run> {
  const last = new Map<Y.XmlElement, Y.ID | undefined>();
  const lastOf = (holder: Y.XmlElement) => {
    if (!last.has(holder)) {
      last.set(holder, [...everythingIn(holder)].findLast(({ item }) => !item.deleted)?.item.id);
    }
    return last.get(holder);
  };
  return new Set(
    runs.filter(({ spans, holder }) => {
      const [end, id] = [spans.at(-1), lastOf(holder)];
      return end?.client === id?.client && end?.clock === id?.clock;
    }),
  );
}

/**
 * The letters of a block that was written again which can be two letters of the old one: with "TODO" typed beside
 * "TODO", both of them begin and end the line.
 */
function slidingIn({ text, spans }: Run, old: string): Span[] {
  const added = text.length - old.length;
  if (added <= 0) return [];
  const [start] = commonUnits(old, text);
  const [behind] = commonUnits(turned(old), turned(text));
  const from = old.length - behind;
  if (start <= from) return [];
  return [...slice(spans, from, start), ...slice(spans, from + added, start + added)];
}

const turned = (text: string): string => text.split("").reverse().join("");

/** The letters between two places of a text. */
function slice(spans: readonly Span[], from: number, to: number): Span[] {
  let start = 0;
  return spans.flatMap((span) => {
    const [first, last] = [Math.max(from - start, 0), Math.min(to - start, span.len)];
    start += span.len;
    return last > first ? [partOf(span, first, last - first)] : [];
  });
}

/** Whoever writes a text again has written, or got, the first one before. */
const isBefore = (one: Span | undefined, other: Span | undefined): boolean =>
  one?.client !== other?.client || (one?.clock ?? 0) < (other?.clock ?? 0);

/**
 * Where text went, for whatever follows letters and writes nothing. It knows all that the guard knows
 * (`Lineage`, `Received`), which takes a text for new wherever it is in doubt: a wrong match there costs a text. Here one
 * costs no more than the place of a comment that is being written, so this finds more: the parts of a line that
 * somebody has divided and moved within one change, and a line with what was typed beside it.
 *
 * **It is never asked about text that is put back or taken away.**
 */
export class Rewritten {
  readonly lineage: Lineage;
  /** All that others had deleted before the change that is looked at. */
  private readonly deleted = new SpanSet([]);
  private edits: readonly Edit[] = [];
  /** What a copy is known of, from this change. */
  private used = new SpanSet([]);

  /** Text of which nobody can tell whether it was moved to where it is, or typed there. */
  private doubtful = new SpanSet([]);

  constructor(body: Y.XmlFragment, known: Lineage) {
    this.lineage = new Lineage(body);
    known.tell((from, to) => this.hear(from, to));
    const store = body.doc?.store;
    if (!store) return;
    for (const span of spansOf(Y.createDeleteSetFromStructStore(store))) this.deleted.add(span);
  }

  /**
   * In `afterTransaction`, around what the guard finds out: `learn`. What somebody has written and taken away again
   * comes first, as what is there now is a copy of that.
   */
  observe(transaction: Y.Transaction, heard: readonly Heard[], learn: () => void): void {
    this.used = new SpanSet([]);
    this.doubtful = new SpanSet([]);
    this.edits = transaction.local ? [] : this.editsIn(transaction, heard);
    for (const edit of this.edits) this.link(edit, edit.isTaken);
    this.doubtful = new SpanSet(this.edits.flatMap((edit) => this.doubtfulIn(transaction, edit)));
    learn();
    for (const edit of this.edits) this.link(edit, isAlive);
    for (const { named } of heard) for (const span of spansOf(named)) this.deleted.add(span);
  }

  /** The guard has found out that something is a copy. */
  private hear(from: Span, to: Span): void {
    for (const sure of this.doubtful.without(to)) {
      for (const part of this.lineage.newIn([sure])) {
        this.lineage.add(partOf(from, part.clock - to.clock, part.len), part);
      }
    }
  }

  /** The text of which nobody can tell whether it is a copy, among all that somebody has written with the change. */
  private doubtfulIn(transaction: Y.Transaction, edit: Edit): Span[] {
    const { old, now } = this.runsOf(edit, isAlive);
    const [before, after] = [onlyIn(old), onlyIn(now)];
    // A block that was written again is known by its name.
    const sliding = [...after].flatMap(([name, run]) => {
      const source = before.get(name);
      return source && run ? slidingIn(run, source.text) : [];
    });
    const isMoved = ({ holder }: Run) => {
      const block = blockAround(holder);
      const isAdded = block._item === null || isAddedBy(transaction, block._item.id);
      return isAdded && before.has(nameOf(block) ?? "");
    };
    // Also what they have taken away again: a word can be there without a letter by now.
    const written = this.runsOf(edit, () => true).now;
    const whole = new Set(now.map(({ text }) => text));
    const isTorn = ({ text }: Run) => !whole.has(text);
    const often = new Often([...now, ...written.filter(isTorn)].map(({ text }) => text));
    // A few letters can be typed as well as moved if they are not at the end of their line, where a join puts
    // them, or if the same was written somewhere else too. A longer text is no chance.
    const atEnd = areAtEnd(now);
    const short = now.filter(
      (run) =>
        run.text.length < TELLING && !isMoved(run) && (!atEnd.has(run) || often.of(run.text) > 1),
    );
    // An undo writes a text right in front of what it was before.
    const restored = new SpanSet(
      restoredBy(edit.written).flatMap(({ text, spans, before }) => {
        const { content } = Y.getItem(transaction.doc.store, before);
        return content instanceof Y.ContentString && content.str === text ? spans : [];
      }),
    );
    const typed = short.flatMap(({ spans }) => spans);
    return [...sliding, ...typed.flatMap((span) => [...restored.without(span)])];
  }

  private editsIn(transaction: Y.Transaction, heard: readonly Heard[]): Edit[] {
    return addedByOthers(transaction).map(([author, written]) => {
      const own = heard.filter(({ authors }) => authors.has(author));
      const seen = new SpanSet(own.flatMap(({ named }) => spansOf(named)));
      const isTaken = (item: Struct) => seen.has(letterOf(item));
      const saw = (item: Struct) =>
        !isAddedBy(transaction, item.id) && !this.deleted.has(letterOf(item));
      const before = deletedItems(transaction, seen.toDeleteSet()).filter(saw);
      return { written, taken: [...before, ...written.filter(isTaken)], isTaken, saw };
    });
  }

  /** The letters of which the page has nothing, not even a copy, and of which no copy was found in this change. */
  private readonly free = (spans: readonly Span[]): Span[] =>
    this.lineage.missingOf(spans).flatMap(({ span }) => [...this.used.without(span)]);

  private isFree(spans: readonly Span[]): boolean {
    return (
      !spans.some((span) => this.used.has(span)) &&
      this.lineage.liveOf(spans).places.spans().length === 0
    );
  }

  private runsOf({ written, taken, isTaken, saw }: Edit, counts: (item: Struct) => boolean) {
    const [isOld, isNew] = [new Set(taken), new Set(written)];
    const stays = (item: Struct) => saw(item) && !isTaken(item);
    // What the writer saw parts a text, also if somebody else has taken it away meanwhile.
    const parts = (item: Struct) => stays(item) || (!saw(item) && isAlive(item));
    return {
      old: runsOf(taken, (item) => isOld.has(item), stays),
      now: runsOf(written, (item) => isNew.has(item) && counts(item), parts),
    };
  }

  private link(edit: Edit, counts: (item: Struct) => boolean): void {
    if (edit.taken.length === 0) return;
    const { old, now } = this.runsOf(edit, counts);
    this.linkWhole(old, now);
    const unknown = (spans: readonly Span[]) => this.lineage.newIn(spans);
    const among = { free: this.free, unknown, isBefore };
    for (const { from, to } of sharedParts(old, now, among)) this.add(from, to);
  }

  /** The runs that say the same as an old one. Where more say so than there are old ones, some were typed. */
  private linkWhole(old: readonly Run[], now: readonly Run[]): void {
    const isSure = (spans: readonly Span[]) => !spans.some((span) => this.doubtful.has(span));
    const unknown = new Set(now.filter(({ spans }) => this.lineage.isNew(spans) && isSure(spans)));
    const often = byText(now);
    const sources = byText(old);
    for (const [text, copies] of often) {
      const same = sources.get(text) ?? [];
      if (copies.length > same.length) continue;
      const clockOf = ({ spans: [first] }: Run) => first?.clock ?? 0;
      const free = same
        .filter(({ spans }) => this.isFree(spans))
        .toSorted((a, b) => clockOf(a) - clockOf(b));
      let next = 0;
      for (const run of copies.toSorted((a, b) => clockOf(a) - clockOf(b))) {
        const from = free[next];
        // One that was written later is no source of it, and is none for those that were written before.
        if (!from || !unknown.has(run) || !isBefore(from.spans[0], run.spans[0])) continue;
        this.add(from.spans, run.spans);
        next++;
      }
    }
  }

  private add(old: readonly Span[], now: readonly Span[]): void {
    for (const { from, to } of linksTo(old, now)) {
      this.lineage.add(from, to);
      this.used.add(from);
    }
  }
}
