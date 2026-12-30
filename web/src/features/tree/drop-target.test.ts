import { describe, expect, it } from "vitest";

import type { PageOrder, ParentRef } from "@/api/types";
import { testId } from "@/test/ids";
import { atTop } from "@/test/pages";

import { dropTarget, stepMove, stillThere, type Edge, type RowList } from "./drop-target";
import { buildTree, parentKey, patchTree } from "./model";
import { flatten, indexRows, type ItemRow, type PageRow } from "./rows";
import { aChild, aDetached, aNode, aSpace } from "./testing";

const me = testId("UserId", 1);
const page = (n: number) => testId("PageId", n);
const space = (n: number): ParentRef => ({ in: "space", space_id: testId("SpaceId", n) });
const below = (n: number): ParentRef => ({ in: "page", page_id: page(n) });
const before = (n: number): PageOrder => ({ to: "before", page_id: page(n) });
const after = (n: number): PageOrder => ({ to: "after", page_id: page(n) });

/*
 * Space 1 (edit)        Space 2 (view only)     Shared with me
 *   1                     20 (view only)          30 (detached, edit)
 *     2                   21                      31 (detached, view)
 *       3
 *     4  (view only)
 *   5
 *   6  (closed, holds 7)
 */
const tree = buildTree([
  aNode(1),
  aChild(2, 1),
  aChild(3, 2),
  aChild(4, 1, { level: "view" }),
  aNode(5),
  aNode(6),
  aChild(7, 6),
  aNode(20, { ...atTop(testId("SpaceId", 2)), level: "view" }),
  aNode(21, atTop(testId("SpaceId", 2))),
  aDetached(30),
  aDetached(31, { level: "view" }),
]);
const rows = flatten(
  tree,
  { spaces: [aSpace(1), aSpace(2, { level: "view" })], me },
  new Set([parentKey(below(1)), parentKey(below(2))]),
);
const list: RowList = { tree, rows, index: indexRows(rows) };

function item(key: string): ItemRow {
  const row = rows[list.index.get(key) ?? -1];
  if (row === undefined || row.kind === "label") throw new Error(`no row ${key}`);
  return row;
}
function pageRow(n: number): PageRow {
  const row = item(parentKey(below(n)));
  if (row.kind !== "page") throw new Error(`no page ${n}`);
  return row;
}
const spaceRow = (n: number) => item(parentKey(space(n)));

describe("dropTarget", () => {
  it.each<{
    name: string;
    drag: number;
    over: ItemRow;
    edge: Edge;
    depth?: number;
    to: [ParentRef, PageOrder] | null;
  }>([
    {
      name: "above a page: before it",
      drag: 5,
      over: pageRow(2),
      edge: "before",
      to: [below(1), before(2)],
    },
    {
      name: "onto a page: into it, last",
      drag: 5,
      over: pageRow(2),
      edge: "into",
      to: [below(2), { to: "last" }],
    },
    {
      name: "below a closed page: after it",
      drag: 1,
      over: pageRow(6),
      edge: "after",
      to: [space(1), after(6)],
    },
    {
      name: "below an open page: its first",
      drag: 5,
      over: pageRow(2),
      edge: "after",
      to: [below(2), { to: "first" }],
    },
    {
      name: "onto a space: into it, last",
      drag: 3,
      over: spaceRow(1),
      edge: "into",
      to: [space(1), { to: "last" }],
    },
    {
      name: "below a space's name: its first",
      drag: 5,
      over: spaceRow(1),
      edge: "after",
      to: [space(1), { to: "first" }],
    },
    {
      name: "below the last page of a page, at its depth",
      drag: 5,
      over: pageRow(3),
      edge: "after",
      depth: 3,
      to: [below(2), after(3)],
    },
    {
      name: "below it, one step out: after its parent",
      drag: 5,
      over: pageRow(3),
      edge: "after",
      depth: 2,
      to: [below(1), after(2)],
    },
    {
      name: "further out than the tree goes: as far out as it can",
      drag: 6,
      over: pageRow(4),
      edge: "after",
      depth: 0,
      to: [space(1), after(1)],
    },
    {
      name: "out only from a last page",
      drag: 5,
      over: pageRow(2),
      edge: "before",
      depth: 0,
      to: [below(1), before(2)],
    },
    {
      name: "a shared page into a place of its own",
      drag: 30,
      over: pageRow(5),
      edge: "into",
      to: [below(5), { to: "last" }],
    },

    { name: "not onto itself", drag: 2, over: pageRow(2), edge: "into", to: null },
    { name: "not next to itself", drag: 2, over: pageRow(2), edge: "before", to: null },
    { name: "not into a page below itself", drag: 1, over: pageRow(3), edge: "into", to: null },
    {
      name: "not next to a page below itself",
      drag: 1,
      over: pageRow(3),
      edge: "before",
      to: null,
    },
    {
      name: "not as the first of its own open self",
      drag: 2,
      over: pageRow(2),
      edge: "after",
      to: null,
    },
    {
      name: "not where it is: before the page after it",
      drag: 5,
      over: pageRow(6),
      edge: "before",
      to: null,
    },
    {
      name: "not where it is: after the page before it",
      drag: 6,
      over: pageRow(5),
      edge: "after",
      to: null,
    },
    {
      name: "not where it is: into its own parent",
      drag: 2,
      over: pageRow(1),
      edge: "into",
      to: null,
    },
    {
      name: "not a page the reader may not change",
      drag: 4,
      over: pageRow(5),
      edge: "into",
      to: null,
    },
    {
      name: "not into a page the reader may not change",
      drag: 5,
      over: pageRow(4),
      edge: "into",
      to: null,
    },
    {
      name: "not into a space the reader may not change",
      drag: 5,
      over: spaceRow(2),
      edge: "into",
      to: null,
    },
    {
      name: "not next to a page in such a space",
      drag: 5,
      over: pageRow(20),
      edge: "before",
      to: null,
    },
    { name: "not above a space", drag: 5, over: spaceRow(1), edge: "before", to: null },
    {
      name: "not among what was shared, which has no order",
      drag: 5,
      over: pageRow(30),
      edge: "before",
      to: null,
    },
    {
      name: "not onto the heading of what was shared",
      drag: 5,
      over: item("shared"),
      edge: "into",
      to: null,
    },
  ])("$name", ({ drag, over, edge, depth = over.kind === "page" ? over.indent : 0, to }) => {
    const drop = dropTarget(list, pageRow(drag), over, edge, depth);
    expect(drop === null ? null : [drop.parent, drop.order]).toEqual(to);
  });

  it("says where to draw the mark: on a row, or as a line between two", () => {
    const at = (n: number) => list.index.get(parentKey(below(n)));
    expect(dropTarget(list, pageRow(5), pageRow(2), "into", 0)?.mark).toEqual({
      on: parentKey(below(2)),
    });
    expect(dropTarget(list, pageRow(5), pageRow(2), "before", 0)?.mark).toEqual({
      above: at(2),
      indent: 2,
    });
    expect(dropTarget(list, pageRow(5), pageRow(3), "after", 2)?.mark).toEqual({
      above: (at(3) ?? 0) + 1,
      indent: 2,
    });
    expect(dropTarget(list, pageRow(5), pageRow(2), "after", 0)?.mark).toEqual({
      above: (at(2) ?? 0) + 1,
      indent: 3,
    });
  });
});

describe("stepMove", () => {
  it.each<{
    name: string;
    drag: number;
    step: "up" | "down" | "in" | "out";
    to: [ParentRef, PageOrder] | null;
  }>([
    { name: "up: before the page above", drag: 5, step: "up", to: [space(1), before(1)] },
    { name: "down: after the page below", drag: 5, step: "down", to: [space(1), after(6)] },
    { name: "in: the last of the page above", drag: 5, step: "in", to: [below(1), { to: "last" }] },
    { name: "out: after its parent", drag: 3, step: "out", to: [below(1), after(2)] },
    { name: "not up from the top", drag: 1, step: "up", to: null },
    { name: "not down from the end", drag: 6, step: "down", to: null },
    { name: "not into a page the reader may not change", drag: 21, step: "in", to: null },
    { name: "not within a space the reader may not change", drag: 21, step: "up", to: null },
    { name: "not in without a page above", drag: 2, step: "in", to: null },
    { name: "not out of a space", drag: 1, step: "out", to: null },
    { name: "not a page the reader may not change", drag: 4, step: "up", to: null },
    { name: "not among what was shared", drag: 30, step: "down", to: null },
  ])("$name", ({ drag, step, to }) => {
    const drop = stepMove(list, pageRow(drag), step);
    expect(drop === null ? null : [drop.parent, drop.order]).toEqual(to);
  });
});

describe("stillThere", () => {
  /** The rows after a change that the dragging did not see. */
  function changedBy(changed: Parameters<typeof patchTree>[1], removed: number[] = []): RowList {
    const next = patchTree(tree, changed, removed.map(page));
    return { tree: next, rows, index: list.index };
  }

  it.each<{ name: string; now: RowList; to: [ParentRef, PageOrder]; there: boolean }>([
    { name: "nothing changed", now: list, to: [below(1), after(2)], there: true },
    { name: "into a space", now: list, to: [space(1), { to: "last" }], there: true },
    {
      name: "the page it goes into is gone",
      now: changedBy([], [2]),
      to: [below(2), { to: "last" }],
      there: false,
    },
    {
      name: "the page it goes next to is gone",
      now: changedBy([], [2]),
      to: [below(1), after(2)],
      there: false,
    },
    {
      name: "the page it goes next to went elsewhere",
      now: changedBy([aNode(2)]),
      to: [below(1), before(2)],
      there: false,
    },
    {
      name: "the page itself is gone",
      now: changedBy([], [5]),
      to: [below(1), { to: "last" }],
      there: false,
    },
    {
      name: "a space that is not listed",
      now: list,
      to: [space(9), { to: "first" }],
      there: false,
    },
  ])("$name", ({ now, to, there }) => {
    expect(stillThere(now, pageRow(5), { parent: to[0], order: to[1] })).toBe(there);
  });
});
