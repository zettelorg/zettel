import { describe, expect, it } from "vitest";

import type { ParentRef } from "@/api/types";
import { testId } from "@/test/ids";

import { buildTree, parentKey } from "./model";
import { flatten, indexRows } from "./rows";
import { aChild, aDetached, aNode, aSpace } from "./testing";
import { keyIntent, typeAhead, TYPE_AHEAD_REACH, type Pressed } from "./tree-keys";

const me = testId("UserId", 1);
const space = (n: number): ParentRef => ({ in: "space", space_id: testId("SpaceId", n) });
const below = (n: number): ParentRef => ({ in: "page", page_id: testId("PageId", n) });
const S1 = parentKey(space(1));
const P = (n: number) => parentKey(below(n));

/*
 * # Spaces
 * Space 1
 *   Alpha (1, open)
 *     Beta (2, closed, holds 3)
 *     Gamma (4, view only)
 *   Berlin (5)
 * Shared with me
 * (untitled) (9)
 */
const tree = buildTree([
  aNode(1, { title: "Alpha" }),
  aChild(2, 1, { title: "Beta" }),
  aChild(3, 2, { title: "Hidden" }),
  aChild(4, 1, { title: "Gamma", level: "view" }),
  aNode(5, { title: "Berlin" }),
  aDetached(9, { title: "" }),
]);
const rows = flatten(tree, { spaces: [aSpace(1)], me }, new Set([P(1)]));
const list = { tree, rows, index: indexRows(rows) };
const press = (key: string, more: Partial<Pressed> = {}): Pressed => ({
  key,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  ...more,
});

describe("keyIntent", () => {
  it.each([
    { name: "down: the next row", at: S1, key: "ArrowDown", to: P(1) },
    { name: "down from the last row: nowhere", at: P(9), key: "ArrowDown", to: null },
    { name: "up: the row before, never the heading", at: S1, key: "ArrowUp", to: null },
    { name: "up into what is open above", at: P(5), key: "ArrowUp", to: P(4) },
    { name: "home: the first row", at: P(5), key: "Home", to: S1 },
    { name: "end: the last row", at: S1, key: "End", to: P(9) },
    { name: "right on an open page: its first page", at: P(1), key: "ArrowRight", to: P(2) },
    { name: "right on a page without pages: nowhere", at: P(5), key: "ArrowRight", to: null },
    { name: "left on a closed page: what it is in", at: P(2), key: "ArrowLeft", to: P(1) },
    { name: "left on a page at the top: its space", at: P(5), key: "ArrowLeft", to: S1 },
    { name: "left on a shared page: its section", at: P(9), key: "ArrowLeft", to: "shared" },
    { name: "page down: ten rows on, or the last", at: S1, key: "PageDown", to: P(9) },
    { name: "page up: ten rows back, or the first", at: P(5), key: "PageUp", to: S1 },
  ])("$name", ({ at, key, to }) => {
    expect(keyIntent(list, at, press(key))).toEqual(to === null ? null : { do: "focus", key: to });
  });

  it.each([
    { name: "right opens a closed page", at: P(2), key: "ArrowRight" },
    { name: "left closes an open page", at: P(1), key: "ArrowLeft" },
    { name: "left closes an open space", at: S1, key: "ArrowLeft" },
    { name: "enter opens or closes a space", at: S1, key: "Enter" },
    { name: "the space bar does the same", at: "shared", key: " " },
  ])("$name", ({ at, key }) => {
    expect(keyIntent(list, at, press(key))).toEqual({ do: "toggle", key: at });
  });

  it.each(["Enter", " "])("%j opens the page", (key) => {
    expect(keyIntent(list, P(2), press(key))).toMatchObject({ do: "open", row: { key: P(2) } });
  });

  it("F2 renames a page the reader may change, and no other row", () => {
    expect(keyIntent(list, P(2), press("F2"))).toMatchObject({ do: "rename", row: { key: P(2) } });
    expect(keyIntent(list, P(4), press("F2"))).toBeNull();
    expect(keyIntent(list, S1, press("F2"))).toBeNull();
  });

  it.each([
    { key: "ArrowUp", step: "up" },
    { key: "ArrowDown", step: "down" },
    { key: "ArrowRight", step: "in" },
    { key: "ArrowLeft", step: "out" },
  ])("Alt and $key move the page one step $step", ({ key, step }) => {
    expect(keyIntent(list, P(2), press(key, { altKey: true }))).toMatchObject({
      do: "step",
      step,
      row: { key: P(2) },
    });
    expect(keyIntent(list, S1, press(key, { altKey: true }))).toBeNull();
  });

  it("leaves the browser's own keys alone, and keys it has no use for", () => {
    expect(keyIntent(list, P(2), press("ArrowDown", { ctrlKey: true }))).toBeNull();
    expect(keyIntent(list, P(2), press("ArrowDown", { metaKey: true }))).toBeNull();
    expect(keyIntent(list, P(2), press("Tab"))).toBeNull();
    expect(keyIntent(list, "gone", press("ArrowDown"))).toBeNull();
  });
});

describe("typeAhead", () => {
  it.each([
    { name: "the next row that starts with the letter", from: S1, text: "b", to: P(2) },
    { name: "the same letter again: the one after", from: P(2), text: "b", to: P(5) },
    { name: "around the end to the start", from: P(5), text: "a", to: P(1) },
    { name: "more letters: the row on which focus is may stay", from: P(2), text: "be", to: P(2) },
    { name: "more letters narrow it down", from: P(2), text: "ber", to: P(5) },
    { name: "whatever the case", from: S1, text: "GAM", to: P(4) },
    { name: "a page without a title by what it is called", from: S1, text: "unt", to: P(9) },
    { name: "a space by its name", from: P(5), text: "spa", to: S1 },
    { name: "nothing that is not shown", from: S1, text: "hid", to: null },
    { name: "nothing for a letter no row starts with", from: S1, text: "z", to: null },
  ])("finds $name", ({ from, text, to }) => {
    expect(typeAhead(list, from, text)).toBe(to);
  });

  it("looks at no more rows than its reach, however long the list is", () => {
    const many = Array.from({ length: TYPE_AHEAD_REACH + 50 }, (_, n) =>
      aNode(n + 1, { title: "Same" }),
    );
    many.push(aNode(900_000, { title: "Zebra" }));
    const big = buildTree(many);
    const bigRows = flatten(big, { spaces: [aSpace(1)], me }, new Set());
    let read = 0;
    const counting = bigRows.map((row) =>
      row.kind === "page"
        ? {
            ...row,
            get node() {
              read += 1;
              return row.node;
            },
          }
        : row,
    );
    const found = typeAhead({ tree: big, rows: counting, index: indexRows(bigRows) }, S1, "z");
    expect(found).toBeNull();
    expect(read).toBeLessThanOrEqual(TYPE_AHEAD_REACH);
  });
});
