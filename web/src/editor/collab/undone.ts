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
  /**
   * What it may take away. An undo takes back what the edit had added, and a redo removes again what it
   * had removed, and each of them what the step before it revived.
   */
  meant: Parts;
  transaction: Y.Transaction;
}

/** What a step took away and must not have, and what nobody had expected back. */
export interface Outcome {
  /** Dead blocks of which no copy is left. */
  blocks: Y.XmlElement[];
  runs: LostRun[];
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

/**
 * The text and inline nodes that are gone with this step from everywhere, although the edit had only
 * written them again, or somebody else had typed them.
 */
function lastCopies({ transaction, meant }: Step, lineage: Lineage): Span[] {
  const allowed = new SpanSet(rootsOf(lineage, meant.text));
  // Two copies can go at once. One comes back.
  const settled = new SpanSet([]);
  const taken = contentOf(deletedItems(transaction, transaction.deleteSet));
  return taken.flatMap((span) =>
    [...lineage.rootsOf(span)].flatMap((copy) =>
      [...allowed.without(copy.root)]
        .flatMap((root) => [...settled.without(root)])
        .flatMap((root) => {
          settled.add(root);
          return [...lineage.aliveOf(root).without(root)];
        })
        .map((root) => ofRoot(copy, root)),
    ),
  );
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
  const { transaction } = step;
  const revived = revivedBy(step, body, lineage);
  const kept = new SpanSet(lastCopies(step, lineage));
  const meant = spansOf(transaction.deleteSet).flatMap((span) => [...kept.without(span)]);
  const runs = collectLostContent({
    transaction,
    fragment: body,
    explicit: new SpanSet(meant).toDeleteSet(),
    isOurs: () => true,
  });
  return { runs, blocks: lastBlocks(step, body, runs), revived };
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
