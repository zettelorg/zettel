import type * as Y from "yjs";

import { blocksOf, elementIn } from "./blocks";
import {
  addedItems,
  contentOf,
  deletedItems,
  isAddedBy,
  isAlive,
  spansIn,
  type Struct,
  wasThereBefore,
} from "./changes";
import { addsNothing } from "./copies";
import type { Parts } from "./edits";
import { itemsOf, nameOf, sizeOfAll } from "./inlinePieces";
import { type Copied, type Lineage, ofRoot } from "./lineage";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";
import { type Span, SpanSet, spansOf } from "./spans";

/**
 * What an undo or a redo did. It may take away only what the edit had added, and bring back only what
 * it had removed; a redo the other way round.
 */
export interface Reverted {
  takes: Parts;
  brings: Parts;
}

export interface Step extends Reverted {
  transaction: Y.Transaction;
}

/** What has to be put right after a step. */
export interface Outcome {
  /** Dead blocks that it must not take, and of which no copy is left. */
  blocks: Y.XmlElement[];
  runs: LostRun[];
  /**
   * What it was to bring back, and has not: Yjs restores it into the last copy that it knows of the
   * block, and somebody has written another one since.
   */
  unborn: LostRun[];
  /**
   * What was gone from everywhere before, by whomever, and is back all the same: Yjs restores a line as
   * the edit found it.
   */
  unwanted: Span[];
}

/** What parts of the page were first typed as. */
export const rootsOf = (lineage: Lineage, spans: readonly Span[]): Span[] =>
  spans.flatMap((span) => Array.from(lineage.rootsOf(span), ({ root }) => root));

/** The parts whose roots are in the set. */
export const amongOf = (parts: readonly Copied[], roots: SpanSet): Span[] =>
  parts.flatMap((copy) => Array.from(roots.within(copy.root), (root) => ofRoot(copy, root)));

export const notAmong = (parts: readonly Copied[], roots: SpanSet): Span[] =>
  parts.flatMap((copy) => Array.from(roots.without(copy.root), (root) => ofRoot(copy, root)));

/** The text and the inline nodes that a transaction took, as what `spans` are lost of it. */
export function runsOf(
  transaction: Y.Transaction,
  body: Y.XmlFragment,
  spans: readonly Span[],
): LostRun[] {
  if (spans.length === 0) return [];
  const lost = new SpanSet(spans);
  const others = spansOf(transaction.deleteSet).flatMap((span) => [...lost.without(span)]);
  return collectLostContent({
    transaction,
    fragment: body,
    explicit: new SpanSet(others).toDeleteSet(),
    isOurs: () => true,
  });
}

/**
 * Dead blocks that nobody has a copy of, and that the edit had neither made nor removed. One that it
 * had is needed all the same when some of the text in it has to stay.
 */
function lastBlocks(
  { transaction, takes }: Step,
  body: Y.XmlFragment,
  runs: readonly LostRun[],
): Y.XmlElement[] {
  const holders = new Set(runs.map(({ container }) => container));
  const present = new Map<string, Y.XmlElement[]>();
  const note = (block: Y.XmlElement) => {
    const name = nameOf(block) ?? "";
    present.set(name, [...(present.get(name) ?? []), block]);
  };
  for (const block of blocksOf(body)) note(block);
  const lost: Y.XmlElement[] = [];
  for (const item of deletedItems(transaction, transaction.deleteSet)) {
    const block = item.parent === body ? elementIn(item) : null;
    const name = block && nameOf(block);
    if (!block || name === null) continue;
    if (takes.blocks.has(name) && !holders.has(block)) continue;
    // Text is looked at on its own. What an image says are attributes of the block.
    const hasAll = (one: Y.XmlElement) => block.length > 0 || addsNothing(block, one);
    if (present.get(name)?.some(hasAll)) continue;
    note(block);
    lost.push(block);
  }
  return lost;
}

/**
 * Compares what the page shows after an undo or a redo with what it showed before. Yjs reverts an edit
 * by deleting what it had written and restoring what it had deleted. But an edit that moves something
 * writes a copy, and what others did meanwhile can leave the step with the last copy to delete, or with
 * something to restore that they have deleted since. Yjs also keeps restored text in one item with its
 * neighbours, and deletes that item to its end.
 */
export function judge(step: Step, body: Y.XmlFragment, lineage: Lineage): Outcome {
  const { transaction, takes, brings } = step;
  const [taken, late]: [Y.Item[], Y.Item[]] = [[], []];
  for (const item of deletedItems(transaction, transaction.deleteSet)) {
    (wasThereBefore(transaction, item) ? taken : late).push(item);
  }
  const mayTake = new SpanSet(rootsOf(lineage, takes.text));
  const mayBring = new SpanSet(rootsOf(lineage, brings.text));
  // First: what is gone now is forgotten as soon as somebody asks what is there now.
  const wasThere = (item: Struct) => wasThereBefore(transaction, item);
  const revived = lineage.missingOf(contentOf(addedItems(transaction)), wasThere);
  const unwanted = notAmong(revived, mayBring);
  const runs = runsOf(transaction, body, notAmong(lineage.missingOf(contentOf(taken)), mayTake));
  return {
    runs,
    unborn: runsOf(transaction, body, amongOf(lineage.missingOf(contentOf(late)), mayBring)),
    unwanted,
    blocks: lastBlocks(step, body, runs),
  };
}

/**
 * The blocks without text that the step restored for nothing: somebody had deleted them since, and it was
 * not to bring them back. To be asked when the unwanted text is gone.
 */
export function uselessBlocks({ transaction, brings }: Step, body: Y.XmlFragment): Y.XmlElement[] {
  const isRestored = ({ _item: item }: Y.XmlElement) => item && isAddedBy(transaction, item.id);
  const restored = blocksOf(body).filter(
    (block) => isRestored(block) && spansIn(block, isAlive).length === 0,
  );
  if (restored.length === 0) return [];
  const before = [...itemsOf(body)].filter((item) => wasThereBefore(transaction, item));
  const names = new Set(
    before
      .map(elementIn)
      .map((block) => block && nameOf(block))
      .concat([...brings.blocks]),
  );
  return restored.filter((block) => !names.has(nameOf(block)));
}

/** The set without the text of the runs, so that it is not restored a second time. */
export function without(set: DeleteSet, runs: readonly LostRun[]): DeleteSet {
  if (runs.length === 0) return set;
  const back = new SpanSet(
    runs.flatMap(({ client, pieces }) =>
      client === null
        ? []
        : pieces.map(({ clock, piece }) => ({ client, clock, len: sizeOfAll([piece]) })),
    ),
  );
  return new SpanSet(spansOf(set).flatMap((span) => [...back.without(span)])).toDeleteSet();
}
