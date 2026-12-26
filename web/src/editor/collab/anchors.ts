import * as Y from "yjs";

import { addedItems } from "./changes";

/** Items of one list, by where they are in it. Dead ones count too. */
function placesIn(item: Y.Item): Map<Y.Item | Y.GC, number> {
  let first = item;
  for (let before = item.left; before; before = before.left) first = before;
  const places = new Map<Y.Item | Y.GC, number>();
  for (let next: Y.Item | null = first; next; next = next.right) places.set(next, places.size);
  return places;
}

/** The nearest neighbour that was there when the item was written. */
function neighbour(item: Y.Item, side: "left" | "right"): Y.Item | null {
  const isLater = ({ id }: Y.Item) => id.client === item.id.client && id.clock > item.id.clock;
  let next = item[side];
  while (next && isLater(next)) next = next[side];
  return next;
}

/**
 * Yjs finds a place in a list by two anchors, the items that were on both sides. For what an undo
 * restores, Yjs 13.6 looks for the anchors separately, and can end up with a right one that stands to
 * the left of the item: somebody deletes a word and undoes that, types in it, deletes the block and
 * undoes that too. Everybody else then puts the item somewhere else, and stays with that for good.
 *
 * Gives such items the anchors they would have if they were typed where they stand. Must run in
 * `afterTransaction`, before anybody else gets to see the change. Returns how many there were.
 */
export function straightenAnchors(transaction: Y.Transaction): number {
  const { store } = transaction.doc;
  const lists = new Map<Y.Item["parent"], Map<Y.Item | Y.GC, number>>();
  const placesAround = (item: Y.Item) => {
    const places = lists.get(item.parent) ?? placesIn(item);
    lists.set(item.parent, places);
    return places;
  };
  const crossed = addedItems(transaction).filter((item) => {
    // Attributes are in no list.
    if (!item.rightOrigin || item.parentSub !== null) return false;
    const places = placesAround(item);
    return (places.get(Y.getItem(store, item.rightOrigin)) ?? -1) <= (places.get(item) ?? 0);
  });
  for (const item of crossed) {
    item.origin = neighbour(item, "left")?.lastId ?? null;
    item.rightOrigin = neighbour(item, "right")?.id ?? null;
  }
  return crossed.length;
}
