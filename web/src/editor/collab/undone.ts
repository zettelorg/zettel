import * as Y from "yjs";

import { blocksOf, elementIn, rescuedBy } from "./blocks";
import { addsNothing } from "./copies";
import { holdsInlineContent, units } from "./inlineContent";
import { everythingIn, nodeUnit, lastAttributes, sizeOfAll } from "./inlinePieces";
import { contentIn, type Edit, type Lineage, nameOf, ofRoot } from "./lineage";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";
import { type Span, SpanSet, spansOf } from "./spans";

/** What an undo or a redo did, to an edit made here. */
export interface Step {
  type: "undo" | "redo";
  edit: Edit;
  /** What it was to restore. */
  deletions: DeleteSet;
  transaction: Y.Transaction;
}

/** What a step took away and must not have. */
export interface Taken {
  /** Dead blocks of which no copy is left. */
  blocks: Y.XmlElement[];
  runs: LostRun[];
}

/** An undo takes back what was typed, and a redo discards again what was discarded. */
const meantBy = ({ type, edit }: Step) =>
  type === "undo"
    ? { text: edit.typed, blocks: edit.created }
    : { text: edit.discarded, blocks: edit.removed };

/**
 * The text and inline nodes that are gone with this step from everywhere, although the edit had only
 * written them again, or somebody else had typed them.
 */
function lastCopies(step: Step, lineage: Lineage): Span[] {
  const { transaction } = step;
  const allowed = new SpanSet(
    meantBy(step).text.flatMap((span) => Array.from(lineage.rootsOf(span), ({ root }) => root)),
  );
  // Two copies can go at once. One comes back.
  const settled = new SpanSet([]);
  return contentIn(transaction, transaction.deleteSet).flatMap((span) =>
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

/** Whether the item was there before the step. */
export const wasAliveBefore = ({ transaction }: Pick<Step, "transaction">, item: Y.Item): boolean =>
  !item.deleted || Y.isDeleted(transaction.deleteSet, item.id);

/** Dead blocks that nobody has a copy of, and that the edit had neither made nor removed. */
function lastBlocks(step: Step, body: Y.XmlFragment, runs: readonly LostRun[]): Y.XmlElement[] {
  const { transaction } = step;
  const meant = meantBy(step).blocks;
  const present = new Map<string | null, Y.XmlElement[]>();
  const note = (id: string | null, block: Y.XmlElement) =>
    present.set(id, [...(present.get(id) ?? []), block]);
  for (const block of blocksOf(body)) note(nameOf(block), block);
  const lost: Y.XmlElement[] = [];
  Y.iterateDeletedStructs(transaction, transaction.deleteSet, (struct) => {
    const block = struct instanceof Y.Item && struct.parent === body ? elementIn(struct) : null;
    const id = block && nameOf(block);
    if (!block || id === null || meant.has(id)) return;
    // The text is looked at on its own. The words of an image are attributes of the block.
    const isThere = (one: Y.XmlElement) => holdsInlineContent(block) || addsNothing(block, one);
    if (present.get(id)?.some(isThere)) return;
    // One that was made for lost text goes with the text.
    if (rescuedBy(id) && !runs.some(({ container }) => container === block)) return;
    note(id, block);
    lost.push(block);
  });
  return lost;
}

/** Whether all that the block said before the step is in the live copy of it, if there is one. */
function isElsewhere(step: Step, body: Y.XmlFragment, container: Y.XmlElement): boolean {
  const id = nameOf(container);
  if (id === null) return false;
  const said = [...everythingIn(container)].flatMap(({ item, ...written }) => {
    if (!wasAliveBefore(step, item)) return [];
    if (written.node === null) return written.text.split("");
    return [nodeUnit(written.node.nodeName, lastAttributes(written.node))];
  });
  return blocksOf(body).some((block) => {
    if (block === container || nameOf(block) !== id) return false;
    let next = 0;
    for (const unit of units(block)) if (unit === said[next]) next += 1;
    return next === said.length;
  });
}

/**
 * What an undo or a redo took away although nobody meant that. Yjs reverts an edit by deleting what it
 * had written and restoring what it had deleted. But an edit that moves something writes a copy, and
 * what others did meanwhile can leave the step with the one to delete and nothing to restore. Yjs also
 * keeps restored text in one item with its neighbours, and deletes that item to its end.
 */
export function collectTaken(step: Step, body: Y.XmlFragment, lineage: Lineage): Taken {
  const { transaction } = step;
  lineage.observeUndo(transaction, step.deletions);
  const kept = new SpanSet(lastCopies(step, lineage));
  const meant = spansOf(transaction.deleteSet).flatMap((span) => [...kept.without(span)]);
  const runs = collectLostContent({
    transaction,
    fragment: body,
    explicit: new SpanSet(meant).toDeleteSet(),
    isOurs: () => true,
  }).filter(({ container }) => !container || !isElsewhere(step, body, container));
  return { runs, blocks: lastBlocks(step, body, runs) };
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
