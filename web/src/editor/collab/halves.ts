import type * as Y from "yjs";

import {
  contentOf,
  deletedItems,
  isAddedBy,
  isAlive,
  type Struct,
  wasThereBefore,
} from "./changes";
import { type Lineage, rootsOf } from "./lineage";
import type { DeleteSet, LostRun } from "./lostContent";
import { type Span, SpanSet, spansOf } from "./spans";
import { amongOf, notAmong, runsOf } from "./undone";
import { Unstored } from "./unstored";

/** The text and the inline nodes that a transaction took from the page. */
function takenBy(transaction: Y.Transaction): Span[] {
  const items = deletedItems(transaction, transaction.deleteSet);
  return contentOf(items.filter((item) => wasThereBefore(transaction, item)));
}

/**
 * Two people who see a text twice can each take one away at the same moment. Neither of them has meant
 * the text to go, but nothing is left of it. So whoever takes away one of several copies remembers that
 * until it is stored. If the last copy goes before that, whoever took it did not know, and it is put
 * back. The other one's change is stored already then, so only one of the two does this. What others
 * do later they do knowing that it is the last copy.
 */
export class Halves {
  private readonly body: Y.XmlFragment;
  private readonly lineage: Lineage;
  /** What the text was first typed as. */
  private readonly taken: Unstored<Span>;

  constructor(body: Y.XmlFragment, lineage: Lineage, changes: () => number) {
    this.body = body;
    this.lineage = lineage;
    this.taken = new Unstored(changes);
  }

  /** So many changes are stored. */
  forget(stored: number): void {
    this.taken.forget(stored);
  }

  /** An undo or a redo has taken text away. What it was to take is not missed. */
  noteUndo(transaction: Y.Transaction, meant: readonly Span[]): void {
    const roots = new SpanSet(rootsOf(this.lineage, meant));
    const parts = takenBy(transaction).flatMap((span) => [...this.lineage.rootsOf(span)]);
    this.note(transaction, notAmong(parts, roots));
  }

  /** This client has taken text away in an edit. */
  note(transaction: Y.Transaction, spans: readonly Span[]): void {
    // Nobody else knows of one that the same change has written, or the repair of it.
    const isOther = (item: Struct) => isAlive(item) && !isAddedBy(transaction, item.id);
    const gone = new SpanSet(this.lineage.missingOf(spans, isOther).map(({ root }) => root));
    for (const root of rootsOf(this.lineage, spans)) {
      for (const part of gone.without(root)) this.taken.add(part);
    }
  }

  /**
   * What of that is gone altogether with a change of others, which they have `named`. What they have
   * not is lost with the block it was in, and its author puts it back.
   */
  lostIn(transaction: Y.Transaction, named: DeleteSet): LostRun[] {
    const taken = this.taken.items;
    if (taken.length === 0) return [];
    const explicit = new SpanSet(spansOf(named));
    const gone = takenBy(transaction).flatMap((span) => [...explicit.within(span)]);
    const lost = amongOf(this.lineage.missingOf(gone), new SpanSet(taken));
    // The server knows nothing of this.
    const runs = runsOf(transaction, this.body, lost).map((run) => ({ ...run, client: null }));
    const back = new SpanSet(rootsOf(this.lineage, lost));
    this.taken.keep((span) => !back.has(span));
    return runs;
  }
}
