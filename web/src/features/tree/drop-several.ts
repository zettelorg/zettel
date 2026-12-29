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
  // This runs for every step of a drag, and a space can have thousands of pages.
  const there = new Set(now);
  if (!moved.every((id) => there.has(id))) return false;
  // Dropped onto what they are in already: they stay, as one page does.
  if (order.to === "last") return true;
  const going = new Set(moved);
  const others = now.filter((id) => !going.has(id));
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

/**
 * `moves` as they are sent once the person has said yes to them, while others of the same `batch` are where all
 * of them go: each goes next to the nearest of those, so that all stand in the order of `batch` in the end. As they
 * were, if none is there.
 */
export function besideTheOthers(
  tree: Tree,
  moves: readonly MoveInput[],
  batch: readonly MoveInput["page"][],
): readonly MoveInput[] {
  const waiting = new Map(moves.map((move) => [move.page, move]));
  const [first] = moves;
  if (first === undefined) return moves;
  const inPlace = new Set(tree.childrenOf(first.parent).map(({ id }) => id));
  const isThere = (page: MoveInput["page"]) => inPlace.has(page) && !waiting.has(page);
  const next = batch.find(isThere);
  if (next === undefined) return moves;
  const movesOf = (pages: readonly MoveInput["page"][]) =>
    pages.flatMap((page) => waiting.get(page) ?? []);
  const start = batch.indexOf(next);
  const before = movesOf(batch.slice(0, start)).map((move): MoveInput => ({
    ...move,
    order: { to: "before", page_id: next },
  }));
  let last = next;
  const after = batch.slice(start).flatMap((page): MoveInput[] => {
    if (isThere(page)) last = page;
    return movesOf([page]).map((move) => ({ ...move, order: { to: "after", page_id: last } }));
  });
  // Several go right behind the same page, so the last one goes first.
  return [...before, ...after.toReversed()];
}

/** The pages of `moves` in the order that they stand in afterwards: the way back from `movesTo`. */
export function standing(moves: readonly MoveInput[]): MoveInput["page"][] {
  const pages = moves.map(({ page }) => page);
  const to = moves[0]?.order.to;
  return to === "after" || to === "first" ? pages.toReversed() : pages;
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
