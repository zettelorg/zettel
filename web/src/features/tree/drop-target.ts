import type { PageOrder, ParentRef } from "@/api/types";

import { parentKey, parentOf, type Tree } from "./model";
import { canEdit } from "./names";
import type { ItemRow, PageRow, Row } from "./rows";

/**
 * Where a page lands when it is dropped on a row, and where it goes one step at a time from the
 * keyboard. Both give what the server is asked for, or `null` when there is no such move: the
 * server has the last word on rights, and this only keeps the obvious refusals from being offered.
 */

/** The part of a row the pointer is over: its upper edge, its middle, or its lower edge. */
export type Edge = "before" | "into" | "after";

/** Where the move is shown before it is made: on the row that takes the page, or between two rows. */
export type DropMark = { on: string } | { above: number; indent: number };

export interface Drop {
  parent: ParentRef;
  order: PageOrder;
  mark: DropMark;
}

/** The rows on screen, with the tree they were made from. */
export interface RowList {
  tree: Tree;
  rows: readonly Row[];
  index: ReadonlyMap<string, number>;
}

function rowAt(list: RowList, key: string): ItemRow | null {
  const row = list.rows[list.index.get(key) ?? -1];
  return row === undefined || row.kind === "label" ? null : row;
}

/** What `row` is as a place to put pages into, if the reader may. */
function holder(row: ItemRow): ParentRef | null {
  if (row.kind === "page") {
    return canEdit[row.node.level] ? { in: "page", page_id: row.node.id } : null;
  }
  return row.self.in === "space" && row.access !== null && canEdit[row.access] ? row.self : null;
}

/** What `row` is in, if the reader may put pages there. What was shared has no place to give. */
function holderOf(list: RowList, row: PageRow): ParentRef | null {
  if (row.parent.in === "shared") return null;
  const above = rowAt(list, parentKey(row.parent));
  return above === null ? null : holder(above);
}

/** Whether `parent` is the page `source` or below it. */
function isWithin(tree: Tree, source: PageRow, parent: ParentRef): boolean {
  if (parent.in === "space") return false;
  const { id } = source.node;
  return parent.page_id === id || tree.ancestors(parent.page_id).some((above) => above.id === id);
}

/** The page next to `row` in its list, `step` places on, if there is one. */
function sibling(tree: Tree, row: PageRow, step: -1 | 1) {
  const list = tree.childrenOf(row.parent);
  return list[list.findIndex(({ id }) => id === row.node.id) + step];
}

/**
 * Below the last page of a page, the pointer's distance from the edge chooses how far out the
 * page goes: after that page, after its parent, and so on, as far as each is the last of its list.
 */
function climb(list: RowList, from: PageRow, depth: number): PageRow {
  let row = from;
  while (depth < row.indent && sibling(list.tree, row, 1) === undefined) {
    const above = row.parent.in === "page" ? rowAt(list, parentKey(row.parent)) : null;
    if (above?.kind !== "page") break;
    row = above;
  }
  return row;
}

type Place = Pick<Drop, "order" | "mark"> & { parent: ParentRef | null };

function inside(over: ItemRow, to: "first" | "last", at: number): Place {
  const indent = over.kind === "page" ? over.indent + 1 : 1;
  const mark = to === "last" ? { on: over.key } : { above: at + 1, indent };
  return { parent: holder(over), order: { to }, mark };
}

/** The place the pointer names, before anything is checked. */
function placeAt(list: RowList, over: ItemRow, edge: Edge, depth: number): Place | null {
  const at = list.index.get(over.key) ?? 0;
  if (edge === "into") return inside(over, "last", at);
  if (over.kind === "group") return edge === "after" ? inside(over, "first", at) : null;
  if (edge === "before") {
    const order: PageOrder = { to: "before", page_id: over.node.id };
    return { parent: holderOf(list, over), order, mark: { above: at, indent: over.indent } };
  }
  // The line below an open page is above its first page.
  if (over.twist === "open") return inside(over, "first", at);
  const row = climb(list, over, depth);
  const order: PageOrder = { to: "after", page_id: row.node.id };
  return { parent: holderOf(list, row), order, mark: { above: at + 1, indent: row.indent } };
}

/** Whether the page already stands there, so that moving it would change nothing. */
function isWhereItIs(tree: Tree, source: PageRow, parent: ParentRef, order: PageOrder): boolean {
  if (parentKey(source.parent) !== parentKey(parent)) return false;
  switch (order.to) {
    case "first":
      return sibling(tree, source, -1) === undefined;
    case "last":
      // Dropped onto what it is in already: it stays.
      return true;
    case "before":
      return sibling(tree, source, 1)?.id === order.page_id;
    case "after":
      return sibling(tree, source, -1)?.id === order.page_id;
  }
}

function checked(list: RowList, source: PageRow, place: Place | null): Drop | null {
  const parent = place?.parent ?? null;
  if (place === null || parent === null || !canEdit[source.node.level]) return null;
  const { order, mark } = place;
  if ("page_id" in order && order.page_id === source.node.id) return null;
  if (isWithin(list.tree, source, parent) || isWhereItIs(list.tree, source, parent, order)) {
    return null;
  }
  return { parent, order, mark };
}

/**
 * Where the page of `source` goes when it is dropped on `over`. `depth` is how many steps from
 * the edge the pointer is, which matters below the last page of a page. `null`: not there.
 * Never into itself or below itself, never where the reader may not change things, and never
 * among what was shared, which has no order to take a place in.
 */
export function dropTarget(
  list: RowList,
  source: PageRow,
  over: ItemRow,
  edge: Edge,
  depth: number,
): Drop | null {
  return checked(list, source, placeAt(list, over, edge, depth));
}

/** One step with the keyboard: among its siblings, into the page above, or out after its parent. */
export type Step = "up" | "down" | "in" | "out";

function stepPlace(list: RowList, row: PageRow, step: Step): Place | null {
  const mark = { on: row.key };
  switch (step) {
    case "up":
    case "down": {
      const next = sibling(list.tree, row, step === "up" ? -1 : 1);
      if (next === undefined) return null;
      const to = step === "up" ? "before" : "after";
      return { parent: holderOf(list, row), order: { to, page_id: next.id }, mark };
    }
    case "in": {
      const above = sibling(list.tree, row, -1);
      if (above === undefined || !canEdit[above.level]) return null;
      return { parent: { in: "page", page_id: above.id }, order: { to: "last" }, mark };
    }
    case "out": {
      const above = row.parent.in === "page" ? rowAt(list, parentKey(row.parent)) : null;
      if (above?.kind !== "page") return null;
      const order: PageOrder = { to: "after", page_id: above.node.id };
      return { parent: holderOf(list, above), order, mark };
    }
  }
}

/** The same moves as dragging makes, one step at a time, for the keyboard. */
export function stepMove(list: RowList, row: PageRow, step: Step): Drop | null {
  return checked(list, row, stepPlace(list, row, step));
}

/**
 * Whether a move that was aimed at one list of rows can still be made in another: the page, what
 * it goes into and the page it goes next to are all still there, and that page is still in the
 * same place. The rows stand still while a page is dragged, and the tree may have changed under
 * them by the time it is dropped.
 */
export function stillThere(
  now: RowList,
  row: PageRow,
  drop: Pick<Drop, "parent" | "order">,
): boolean {
  const { tree } = now;
  if (!tree.byId.has(row.node.id)) return false;
  const { parent, order } = drop;
  const placeThere =
    parent.in === "page" ? tree.byId.has(parent.page_id) : now.index.has(parentKey(parent));
  if (!placeThere) return false;
  if (order.to === "first" || order.to === "last") return true;
  const next = tree.byId.get(order.page_id);
  return next !== undefined && parentKey(parentOf(next)) === parentKey(parent);
}
