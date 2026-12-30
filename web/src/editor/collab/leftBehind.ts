import * as Y from "yjs";

import { originalId } from "../schema/ids";
import {
  type Beside,
  findBeside,
  findText,
  type Found,
  leastOf,
  type Spot,
  TELLING_PART,
} from "./beside";
import { isAlive, isContent } from "./changes";
import { placeIn } from "./inlineContent";
import { sizeOfAll } from "./inlinePieces";
import type { Lineage } from "./lineage";
import { containerOf, lostIn, type LostRun } from "./lostContent";
import type { Follow } from "./rescue";
import { addedByOthers } from "./runs";
import { itemsIn, type Span, SpanSet } from "./spans";
import { Knowledge, strandedIn, type Told } from "./stranded";

/** The text of a run, by where it was written. */
export const ownSpans = ({ writer, pieces }: LostRun): Span[] =>
  writer === null
    ? []
    : pieces.map(({ clock, piece }) => ({ client: writer, clock, len: sizeOfAll([piece]) }));

/**
 * What this client has typed into a text that others have moved away at the same moment. It is alive and in its old
 * place, and has to go where the text around it went.
 */
export class LeftBehind implements Follow {
  private readonly body: Y.XmlFragment;
  private readonly lineage: Lineage;
  private readonly knowledge: Knowledge;
  private runs: LostRun[] = [];
  /** The blocks and cells into which others have written since the last repair. */
  private written = new Set<Y.XmlElement>();

  constructor(body: Y.XmlFragment, lineage: Lineage, now: () => number) {
    this.body = body;
    this.lineage = lineage;
    this.knowledge = new Knowledge(body.doc?.clientID ?? 0, now);
  }

  /** This client has made one more change. */
  wrote(): void {
    const { doc } = this.body;
    if (doc) this.knowledge.wrote(Y.getState(doc.store, doc.clientID));
  }

  /** So many of its changes are stored. */
  forget(changes: number): void {
    this.knowledge.forget(changes);
  }

  /** In `afterTransaction`, for every change of others, when it is known what of it is a copy. */
  observe(transaction: Y.Transaction, told: readonly Told[]): void {
    this.knowledge.hear(told);
    for (const [, items] of addedByOthers(transaction)) {
      for (const item of items) {
        const holder = isAlive(item) && isContent(item) ? containerOf(item) : null;
        if (holder) this.written.add(holder);
      }
    }
    for (const [holder, spans] of strandedIn(transaction, told, this.knowledge)) {
      const isStranded = ({ client, clock }: Y.ID) => spans.has({ client, clock, len: 1 });
      // Whatever else has gone from there, its author saw.
      const explicit = transaction.deleteSet;
      const loss = { transaction, fragment: this.body, explicit, isStranded };
      this.runs.push(...lostIn({ ...loss, isOurs: () => false }, holder, this.body));
    }
  }

  /** What has to be taken away and written again. What has nowhere to go stays where it is. */
  take(): LostRun[] {
    const { runs } = this;
    this.runs = [];
    // Two people can have left the same text behind, one after the other, while the page waited.
    const taken = new SpanSet([]);
    return runs.filter((run) => {
      const spans = ownSpans(run);
      if (spans.some((span) => taken.has(span))) return false;
      if (!this.isThere(run) || !this.hasMoved(run)) return false;
      for (const span of spans) taken.add(span);
      return true;
    });
  }

  /** All that others have written is in its place. */
  settled(): void {
    this.written.clear();
  }

  beside(run: LostRun): Spot | null {
    const found = this.findFor(run);
    if (found?.distance === 0) return found;
    if (found?.isCopy === true) {
      // Nobody knows the letters next to it again. What is known of the others says that the line has moved, and
      // each part of it can be in another one now.
      const { at, agreement } = placeIn(found.home, run.context);
      const least = Math.max(TELLING_PART, agreement + 1);
      const own = agreement > 0 ? { home: found.home, at } : found;
      return findText(run.context, this.homes(), least) ?? own;
    }
    // Something next to it has gone, and what is left stays: it can still be the smaller part of it that does.
    const isInPlace = run.container?._item?.deleted === false;
    return isInPlace ? (this.text(run) ?? found) : found;
  }

  text(run: LostRun): Spot | null {
    return findText(run.context, this.homes(), leastOf(run.torn, run.context));
  }

  private homes(): Y.XmlElement[] {
    return [...this.written].filter(({ _item: item }) => item?.deleted === false);
  }

  /** Where the letters are now that were around a place. */
  find(beside: Beside, name: string | null): Found | null {
    const { doc } = this.body;
    return doc && findBeside(beside, { lineage: this.lineage, doc, name });
  }

  private findFor({ beside, blockId }: LostRun): Found | null {
    return this.find(beside, blockId && originalId(blockId));
  }

  private isThere(run: LostRun): boolean {
    const { doc } = this.body;
    if (!doc) return false;
    return ownSpans(run).every((span) =>
      [...itemsIn(doc.store, span)].every(({ struct }) => isAlive(struct)),
    );
  }

  private hasMoved(run: LostRun): boolean {
    return this.findFor(run)?.isCopy === true || this.text(run) !== null;
  }
}
