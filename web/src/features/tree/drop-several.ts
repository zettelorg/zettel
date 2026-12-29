import type { PageOrder, ParentRef } from "@/api/types";

import type { MoveInput } from "./actions";
import { dropTarget, isWithin, placeAt, type Drop, type Edge, type RowList } from "./drop-target";
import type { Tree } from "./model";
import type { ItemRow, PageRow } from "./rows";

/** Moving one page or several to one place, where they stand together, in the order they have now. */

/** Whether the pages stand there already, side by side and in this order. */
function standThere(
  tree: Tree,
  sources: readonly PageRow[],
  parent: ParentRef,
  order: PageOrder,
): boolean {
  const now = tree.childrenOf(parent).map(({ id }) => id);
  const moved = sources.map(({ node }) => node.id);
  if (!moved.every((id) => now.includes(id))) return false;
  // Dropped onto what they are in already: they stay, as one page does.
  if (order.to === "last") return true;
  const others = now.filter((id) => !moved.includes(id));
  const next = order.to === "first" ? 0 : others.indexOf(order.page_id);
  const then = others.toSpliced(order.to === "after" ? next + 1 : next, 0, ...moved);
  return then.every((id, at) => id === now[at]);
}

/**
 * Where the pages of `sources` go when they are dropped on `over`: as for `dropTarget`, and not
 * into, below or next to one of themselves. None of them is below another one.
 */
export function dropAll(
  list: RowList,
  sources: readonly PageRow[],
  over: ItemRow,
  edge: Edge,
  depth: number,
): Drop | null {
  const [first, ...more] = sources;
  if (first === undefined) return null;
  if (more.length === 0) return dropTarget(list, first, over, edge, depth);
  const place = placeAt(list, over, edge, depth);
  const parent = place?.parent ?? null;
  if (place === null || parent === null) return null;
  const { order, mark } = place;
  const isNextToOne = sources.some(({ node }) => "page_id" in order && order.page_id === node.id);
  if (isNextToOne || sources.some((source) => isWithin(list.tree, source, parent))) return null;
  return standThere(list.tree, sources, parent, order) ? null : { parent, order, mark };
}

/** The moves that bring `pages` to one place, in the order to send them in. */
export function movesTo(
  pages: readonly MoveInput["page"][],
  { parent, order }: Pick<Drop, "parent" | "order">,
): MoveInput[] {
  const moves = pages.map((page) => ({ page, parent, order }));
  // Each goes right behind the same page, or to the very top, so the last one goes first.
  return order.to === "after" || order.to === "first" ? moves.toReversed() : moves;
}
