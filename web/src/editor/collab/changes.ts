import * as Y from "yjs";

import { blocksOf } from "./blocks";
import { everythingIn, inlineNodeIn } from "./inlinePieces";
import type { DeleteSet } from "./lostContent";
import { firstNot, type Span, SpanSet } from "./spans";

/** What this client added in a transaction, and nobody else can have. */
export function addedItems({ doc, beforeState, afterState }: Y.Transaction): Y.Item[] {
  const structs = doc.store.clients.get(doc.clientID) ?? [];
  const placeOf = (state: Map<number, number>) => {
    const clock = state.get(doc.clientID) ?? 0;
    return firstNot(structs, ({ id }) => id.clock < clock);
  };
  return structs
    .slice(placeOf(beforeState), placeOf(afterState))
    .flatMap((one) => (one instanceof Y.Item ? [one] : []));
}

/** The live blocks that came with a transaction, whoever made them. */
export const addedBlocks = (transaction: Y.Transaction, body: Y.XmlFragment): Y.XmlElement[] =>
  blocksOf(body).filter(({ _item: item }) => item && isAddedBy(transaction, item.id));

/** Of what Yjs holds, dead or alive. */
export type Struct = Pick<Y.Item, "id" | "deleted">;

/** Whether something with this id came with the transaction. */
export const isAddedBy = (
  { beforeState }: Y.Transaction,
  { client, clock }: Pick<Y.ID, "client" | "clock">,
): boolean => clock >= (beforeState.get(client) ?? 0);

/** Whether the item was there when the transaction began. Must be asked when that is over. */
export const wasThereBefore = (transaction: Y.Transaction, item: Struct): boolean =>
  !isAddedBy(transaction, item.id) &&
  (!item.deleted || Y.isDeleted(transaction.deleteSet, item.id));

export function deletedItems(transaction: Y.Transaction, set: DeleteSet): Y.Item[] {
  const items: Y.Item[] = [];
  Y.iterateDeletedStructs(transaction, set, (struct) => {
    if (struct instanceof Y.Item) items.push(struct);
  });
  return items;
}

export const isContent = (item: Y.Item): boolean =>
  item.content instanceof Y.ContentString || inlineNodeIn(item) !== null;

/** The text and the inline nodes among the items. An inline node has the clock it begins at. */
export const contentOf = (items: readonly Y.Item[]): Span[] =>
  items
    .filter(isContent)
    .map(({ id, length }) => ({ client: id.client, clock: id.clock, len: length }));

export const isAlive = ({ deleted }: Struct): boolean => !deleted;

/** The text and the inline nodes in a block or a text that `count`, in their order. */
export const spansIn = (
  type: Y.XmlElement | Y.XmlText,
  counts: (item: Y.Item) => boolean,
): Span[] => contentOf(Array.from(everythingIn(type), ({ item }) => item).filter(counts));

/** Yjs types the keys more narrowly than what they are looked up with. */
const changedTypes = (transaction: Y.Transaction): ReadonlyMap<unknown, unknown> =>
  transaction.changed;

export const hasChanged = (transaction: Y.Transaction, body: Y.XmlFragment): boolean =>
  changedTypes(transaction).has(body);

export function deleteSpans(transaction: Y.Transaction, spans: readonly Span[]): void {
  Y.iterateDeletedStructs(transaction, new SpanSet(spans).toDeleteSet(), (struct) => {
    if (struct instanceof Y.Item) struct.delete(transaction);
  });
}
