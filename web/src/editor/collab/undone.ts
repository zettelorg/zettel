import type * as Y from "yjs";

import { blocksOf, elementIn } from "./blocks";
import { addedItems, contentOf, deletedItems, type Struct, wasThereBefore } from "./changes";
import { addsNothing } from "./copies";
import type { Parts } from "./edits";
import { itemsOf, nameOf, sizeOfAll } from "./inlinePieces";
import { type Lineage, ofRoot } from "./lineage";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";
import { type Span, SpanSet, spansOf } from "./spans";

/** What an undo or a redo did. */
export interface Step {
  /** What it may take away. */
  meant: Parts;
  transaction: Y.Transaction;
}

/** What a step took away and must not have, and what nobody had expected back. */
export interface Outcome {
  /** Dead blocks of which no copy is left. */
  blocks: Y.XmlElement[];
  runs: LostRun[];
  /**
   * What the step was to bring back, and has not: Yjs restores it into the last copy that it knows of
   * the block, and somebody has written another one since.
   */
  unborn: LostRun[];
  /**
   * What somebody had deleted, and the step brought back all the same: Yjs restores a line as the edit
   * found it. The next step may take that away again.
   */
  revived: Parts;
}

/** What parts of the page were first typed as. */
const rootsOf = (lineage: Lineage, spans: readonly Span[]): Span[] =>
  spans.flatMap((span) => Array.from(lineage.rootsOf(span), ({ root }) => root));

/** What the step brought back that was on the page neither as itself nor as a copy. */
function revivedBy({ transaction }: Step, body: Y.XmlFragment, lineage: Lineage): Parts {
  const restored = addedItems(transaction);
  const wasThere = (item: Struct) => wasThereBefore(transaction, item);
  const text = rootsOf(lineage, contentOf(restored)).flatMap((root) => [
    ...lineage.aliveOf(root, wasThere).without(root),
  ]);
  const namesOf = (items: readonly Y.Item[]) =>
    items.flatMap((item) => {
      const block = item.parent === body ? elementIn(item) : null;
      return block ? [nameOf(block) ?? ""] : [];
    });
  const present = new Set(namesOf([...itemsOf(body)].filter(wasThere)));
  const blocks = namesOf(restored).filter((name) => !present.has(name));
  return { text, blocks: new Set(blocks) };
}

/** The parts of the text and the inline nodes among the items that are not on the page, nor `allowed`. */
function missingOf(items: readonly Y.Item[], lineage: Lineage, allowed: SpanSet): Span[] {
  return contentOf(items).flatMap((span) =>
    [...lineage.rootsOf(span)].flatMap((copy) =>
      [...allowed.without(copy.root)]
        .flatMap((root) => [...lineage.aliveOf(root).without(root)])
        .map((root) => ofRoot(copy, root)),
    ),
  );
}

/** The text and the inline nodes that a step took, as what `spans` are lost of it. */
function runsOf({ transaction }: Step, body: Y.XmlFragment, spans: readonly Span[]): LostRun[] {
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
  { transaction, meant }: Step,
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
    if (meant.blocks.has(name) && !holders.has(block)) continue;
    // Text is looked at on its own. What an image says are attributes of the block.
    const hasAll = (one: Y.XmlElement) => block.length > 0 || addsNothing(block, one);
    if (present.get(name)?.some(hasAll)) continue;
    note(block);
    lost.push(block);
  }
  return lost;
}

/**
 * What an undo or a redo took away although nobody meant that. Yjs reverts an edit by deleting what it
 * had written and restoring what it had deleted. But an edit that moves something writes a copy, and
 * what others did meanwhile can leave the step with the one to delete and nothing to restore. Yjs also
 * keeps restored text in one item with its neighbours, and deletes that item to its end.
 */
export function judge(step: Step, body: Y.XmlFragment, lineage: Lineage): Outcome {
  const { transaction, meant } = step;
  const revived = revivedBy(step, body, lineage);
  const dead = deletedItems(transaction, transaction.deleteSet);
  const wasThere = (item: Y.Item) => wasThereBefore(transaction, item);
  // What was gone from everywhere, although the edit had only written it again, or it is somebody else's.
  const allowed = new SpanSet(rootsOf(lineage, meant.text));
  const runs = runsOf(step, body, missingOf(dead.filter(wasThere), lineage, allowed));
  const late = dead.filter((item) => !wasThere(item));
  return {
    runs,
    unborn: runsOf(step, body, missingOf(late, lineage, new SpanSet([]))),
    blocks: lastBlocks(step, body, runs),
    revived,
  };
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
