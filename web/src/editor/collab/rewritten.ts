import * as Y from "yjs";

import { deletedItems, isAddedBy, isAlive, type Struct } from "./changes";
import { Lineage } from "./lineage";
import type { Heard } from "./received";
import { addedByOthers, blockAround, type Run, runsOf } from "./runs";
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

const idOfRun = ([first]: readonly Span[]): string => `${first?.client}:${first?.clock}`;

function byText(runs: readonly Run[]): Map<string, Run[]> {
  const groups = new Map<string, Run[]>();
  for (const run of runs) groups.set(run.text, [...(groups.get(run.text) ?? []), run]);
  return groups;
}

/** Whoever writes a text again has written, or got, the first one before. */
const isBefore = ([one]: readonly Span[], [other]: readonly Span[]): boolean =>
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
    this.edits = transaction.local ? [] : this.editsIn(transaction, heard);
    for (const edit of this.edits) this.link(edit, edit.isTaken);
    this.doubtful = new SpanSet(this.edits.flatMap((edit) => this.doubtfulIn(transaction, edit)));
    learn();
    for (const edit of this.edits) this.link(edit, isAlive);
    for (const { named } of heard) for (const span of spansOf(named)) this.deleted.add(span);
  }

  /** The guard has found out that something is a copy. */
  private hear(from: Span, to: Span): void {
    if (this.doubtful.has(to)) return;
    for (const part of this.lineage.newIn([to])) {
      this.lineage.add(partOf(from, part.clock - to.clock, part.len), part);
    }
  }

  /**
   * What says the same as something that was taken away, where more says so than was taken. In a block that came with
   * the change its name says what it is a copy of.
   */
  private doubtfulIn(transaction: Y.Transaction, edit: Edit): Span[] {
    const { old, now } = this.runsOf(edit, isAlive);
    const [sources, often] = [byText(old), byText(now)];
    const isInOld = ({ holder }: Run) => {
      const item = blockAround(holder)._item;
      return item !== null && !isAddedBy(transaction, item.id);
    };
    return now
      .filter(
        ({ text }) => (often.get(text)?.length ?? 0) > (sources.get(text)?.length ?? Infinity),
      )
      .filter(isInOld)
      .flatMap(({ spans }) => spans);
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

  private readonly isFree = (from: readonly Span[], to: readonly Span[]): boolean =>
    isBefore(from, to) &&
    !from.some((span) => this.used.has(span)) &&
    this.lineage.liveOf(from).spans().length === 0;

  private readonly canBe = (from: readonly Span[], to: readonly Span[]): boolean =>
    this.isFree(from, to) && this.lineage.isNew(to);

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
    for (const { from, to } of sharedParts(old, now, this.canBe)) this.add(from, to);
  }

  /** The runs that say the same as an old one. Where more say so than there are old ones, some were typed. */
  private linkWhole(old: readonly Run[], now: readonly Run[]): void {
    const sources = byText(old);
    const unknown = now.filter(({ spans }) => this.lineage.isNew(spans));
    const often = byText(unknown);
    for (const { text, spans } of unknown) {
      const same = sources.get(text) ?? [];
      if ((often.get(text)?.length ?? 0) > same.length) continue;
      const from = same.find(
        (run) => idOfRun(run.spans) !== idOfRun(spans) && this.canBe(run.spans, spans),
      );
      if (from) this.add(from.spans, spans);
    }
  }

  private add(old: readonly Span[], now: readonly Span[]): void {
    for (const { from, to } of linksTo(old, now)) {
      this.lineage.add(from, to);
      this.used.add(from);
    }
  }
}
