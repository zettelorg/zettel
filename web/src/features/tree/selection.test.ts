import { describe, expect, it } from "vitest";

import type { ParentRef } from "@/api/types";
import { testId } from "@/test/ids";

import type { RowList } from "./drop-target";
import { besideTheOthers, dropAll, movesTo, standing } from "./drop-several";
import { buildTree, parentKey } from "./model";
import { flatten, indexRows, type ItemRow, type PageRow } from "./rows";
import {
  clickPick,
  nothing,
  ranged,
  selectedRows,
  selectIntent,
  toggled,
  topmost,
} from "./selection";
import { aChild, aNode, aSpace } from "./testing";

const page = (n: number) => testId("PageId", n);
const below = (n: number): ParentRef => ({ in: "page", page_id: page(n) });
const inSpace: ParentRef = { in: "space", space_id: testId("SpaceId", 1) };
const P = (n: number) => parentKey(below(n));

/*
 * Space 1
 *   One (1)
 *   Two (2, open)
 *     Inner (5)
 *     Deep (6)
 *   Locked (4, view only)
 *   Three (3)
 */
const tree = buildTree([
  aNode(1, { title: "One" }),
  aNode(2, { title: "Two" }),
  aChild(5, 2, { title: "Inner" }),
  aChild(6, 2, { title: "Deep" }),
  aNode(4, { title: "Locked", level: "view" }),
  aNode(7, { title: "Three" }),
]);
const listOf = (open: readonly string[]): RowList => {
  const rows = flatten(tree, { spaces: [aSpace(1)], me: testId("UserId", 1) }, new Set(open));
  return { tree, rows, index: indexRows(rows) };
};
const list = listOf([P(2)]);
const itemOf = (key: string): ItemRow => {
  const row = list.rows[list.index.get(key) ?? -1];
  if (row === undefined || row.kind === "label") throw new Error(`no row ${key}`);
  return row;
};
const rowsOf = (...ns: number[]): PageRow[] =>
  ns.map((n) => {
    const row = itemOf(P(n));
    if (row.kind !== "page") throw new Error("no page");
    return row;
  });
const titles = (rows: readonly PageRow[]) => rows.map(({ node }) => node.title);
const pick = (...ns: number[]) => ({ keys: new Set(ns.map(P)), anchor: null });

describe("a selection", () => {
  it("takes a page in and lets go of it again, and starts the next range there", () => {
    const one = toggled(nothing, P(1));
    const both = toggled(one, P(7));
    expect(titles(selectedRows(list, both))).toEqual(["One", "Three"]);
    expect(both.anchor).toBe(P(7));
    expect(titles(selectedRows(list, toggled(both, P(1))))).toEqual(["Three"]);
  });

  it("is a range in both directions, without what the person may not change", () => {
    const all = ["Inner", "Deep", "Three"];
    expect(titles(selectedRows(list, ranged(list, P(5), P(7))))).toEqual(all);
    expect(titles(selectedRows(list, ranged(list, P(7), P(5))))).toEqual(all);
  });

  it("begins where it ends when its start is gone", () => {
    const range = ranged(list, P(99), P(5));
    expect(titles(selectedRows(list, range))).toEqual(["Inner"]);
    expect(range.anchor).toBe(P(5));
  });

  it("does not count a page that cannot be seen, below one that was closed", () => {
    expect(titles(selectedRows(listOf([]), pick(1, 5)))).toEqual(["One"]);
  });

  it("means the topmost pages: what is below them goes along", () => {
    expect(titles(topmost(tree, rowsOf(1, 2, 5, 6)))).toEqual(["One", "Two"]);
    expect(titles(topmost(tree, rowsOf(5, 6)))).toEqual(["Inner", "Deep"]);
  });
});

describe("what picks a row", () => {
  const press = (key: string, more: object = {}) => ({
    key,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    ...more,
  });

  it.each([
    [press("ArrowDown", { shiftKey: true }), { do: "range", key: P(2) }],
    [press("End", { shiftKey: true }), { do: "range", key: P(7) }],
    [press(" ", { ctrlKey: true }), { do: "toggle", key: P(1) }],
    [press(" ", { metaKey: true }), { do: "toggle", key: P(1) }],
    [press("Escape"), { do: "clear" }],
    [press("ArrowDown"), null],
    [press("ArrowRight", { shiftKey: true }), null],
    [press("ArrowDown", { altKey: true, shiftKey: true }), null],
    [press("F2"), null],
  ])("%j on the first page is %j", (pressed, intent) => {
    expect(selectIntent(list, P(1), pressed)).toEqual(intent);
  });

  it.each([
    [{ ctrlKey: true }, "toggle"],
    [{ metaKey: true }, "toggle"],
    [{ shiftKey: true }, "range"],
    [{ shiftKey: true, ctrlKey: true }, "range"],
    [{ altKey: true }, null],
    [{}, null],
  ])("a click with %j is %j", (keys, how) => {
    expect(clickPick(press("", keys))).toBe(how);
  });
});

describe("several pages that are dropped", () => {
  const drop = (sources: PageRow[], over: number, edge: "before" | "into" | "after") =>
    dropAll(list, sources, itemOf(P(over)), edge, 1);

  it("go to one place, and stand there in the order they had", () => {
    const [one, inner] = [page(1), page(5)];
    const after = drop(rowsOf(1, 5), 7, "after");
    expect(after).toMatchObject({ parent: inSpace, order: { to: "after", page_id: page(7) } });
    if (after === null) return;
    // Each goes right behind "Three", so the last one is sent first.
    expect(movesTo([one, inner], after).map((move) => move.page)).toEqual([inner, one]);
    const before = drop(rowsOf(1, 5), 7, "before");
    expect(before).toMatchObject({ order: { to: "before", page_id: page(7) } });
    if (before === null) return;
    expect(movesTo([one, inner], before).map((move) => move.page)).toEqual([one, inner]);
    for (const drop of [after, before])
      expect(standing(movesTo([one, inner], drop))).toEqual([one, inner]);
  });

  it("do not go into, below or next to one of themselves", () => {
    expect(drop(rowsOf(1, 2), 2, "into")).toBeNull();
    expect(drop(rowsOf(1, 2), 5, "into")).toBeNull();
    expect(drop(rowsOf(1, 7), 1, "before")).toBeNull();
  });

  it("do not go where the person may not put anything", () => {
    expect(drop(rowsOf(1, 7), 4, "into")).toBeNull();
  });

  it("stand in their order in the end, also those that the person was asked about first", () => {
    const [one, two, three, four] = [page(1), page(2), page(7), page(8)];
    const batch = [one, two, three, four];
    const move = (id: typeof one) => ({
      page: id,
      parent: below(20),
      order: { to: "last" } as const,
    });
    const there = (...ids: (typeof one)[]) =>
      buildTree([aNode(20), ...ids.map((id, at) => ({ ...aChild(30 + at, 20), id }))]);
    const sent = (tree: ReturnType<typeof there>, ...ids: (typeof one)[]) =>
      besideTheOthers(tree, ids.map(move), batch).map(({ page: id, order }) => [id, order]);
    expect(sent(there(one, four), two, three)).toEqual([
      [three, { to: "after", page_id: one }],
      [two, { to: "after", page_id: one }],
    ]);
    expect(sent(there(three), one, two, four)).toEqual([
      [one, { to: "before", page_id: three }],
      [two, { to: "before", page_id: three }],
      [four, { to: "after", page_id: three }],
    ]);
    // Nothing is there yet, so they go where they were to go.
    expect(sent(there(), one, two)).toEqual([
      [one, { to: "last" }],
      [two, { to: "last" }],
    ]);
  });

  it("stay when they stand there already, and move when only some of them do", () => {
    expect(drop(rowsOf(5, 6), 2, "into")).toBeNull();
    expect(drop(rowsOf(1, 2), 4, "before")).toBeNull();
    expect(drop(rowsOf(1, 5), 2, "into")).toMatchObject({ parent: below(2) });
  });
});
