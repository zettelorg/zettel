import { describe, expect, it } from "vitest";

import type { PageOrder, ParentRef } from "@/api/types";
import { testId } from "@/test/ids";

import { buildTree, patchTree, type Tree, type TreeParent } from "./model";
import { applyPending, placeholder, type PendingOp } from "./pending";
import { aChild, aDetached, aNode, inPage, inSpace, shared, testPosition } from "./testing";

const page = (n: number) => testId("PageId", n);
const space = (n: number): ParentRef => ({ in: "space", space_id: testId("SpaceId", n) });
const below = (n: number): ParentRef => ({ in: "page", page_id: page(n) });
const before = (n: number): PageOrder => ({ to: "before", page_id: page(n) });
const after = (n: number): PageOrder => ({ to: "after", page_id: page(n) });
const first: PageOrder = { to: "first" };
const last: PageOrder = { to: "last" };

const titles = (tree: Tree, parent: TreeParent) => tree.childrenOf(parent).map((n) => n.title);
const move = (n: number, parent: ParentRef, order: PageOrder): PendingOp => ({
  op: "move",
  page: page(n),
  parent,
  order,
});

// Space 1: pages 1, 2, 3. Below 1: 4, 5. Below 4: 6. Shared: "Kiwi" (7), "Plum" (8).
const base = buildTree([
  aNode(1),
  aNode(2),
  aNode(3),
  aChild(4, 1),
  aChild(5, 1),
  aChild(6, 4),
  aDetached(7, { title: "Kiwi" }),
  aDetached(8, { title: "Plum" }),
]);

describe("applyPending", () => {
  it("shows the tree as it is while nothing is pending", () => {
    const shown = applyPending(base, []);
    expect(shown.tree).toBe(base);
    expect(shown.pending.size).toBe(0);
  });

  it("shows a new title at once, in the same place", () => {
    const { tree, pending } = applyPending(base, [{ op: "rename", page: page(2), title: "Two" }]);
    expect(titles(tree, inSpace(1))).toEqual(["Page 1", "Two", "Page 3"]);
    expect(tree.byId.get(page(2))?.title).toBe("Two");
    expect(pending.size).toBe(0);
  });

  it("lists a shared page by its new title", () => {
    const { tree } = applyPending(base, [{ op: "rename", page: page(8), title: "Apple" }]);
    expect(titles(tree, shared)).toEqual(["Apple", "Kiwi"]);
  });

  it("shows a new icon, and none", () => {
    const set = applyPending(base, [{ op: "icon", page: page(2), icon: "🌱" }]).tree;
    expect(set.byId.get(page(2))?.icon).toBe("🌱");
    const cleared = applyPending(set, [{ op: "icon", page: page(2), icon: null }]).tree;
    expect(cleared.byId.get(page(2))?.icon).toBeNull();
  });

  it.each([
    { name: "first", order: first, expected: ["Page 3", "Page 4", "Page 5"] },
    { name: "last", order: last, expected: ["Page 4", "Page 5", "Page 3"] },
    { name: "before a page", order: before(5), expected: ["Page 4", "Page 3", "Page 5"] },
    { name: "after a page", order: after(4), expected: ["Page 4", "Page 3", "Page 5"] },
  ])("moves a page into another one, $name", ({ order, expected }) => {
    const { tree, pending } = applyPending(base, [move(3, below(1), order)]);
    expect(titles(tree, inPage(1))).toEqual(expected);
    expect(titles(tree, inSpace(1))).toEqual(["Page 1", "Page 2"]);
    expect(tree.byId.get(page(3))?.parent_page_id).toBe(page(1));
    expect(pending.get(page(3))).toBe("move");
  });

  it.each([
    { name: "up", op: move(3, space(1), before(1)), expected: ["Page 3", "Page 1", "Page 2"] },
    { name: "down", op: move(1, space(1), after(2)), expected: ["Page 2", "Page 1", "Page 3"] },
    { name: "to the end", op: move(1, space(1), last), expected: ["Page 2", "Page 3", "Page 1"] },
    {
      name: "to where it is",
      op: move(2, space(1), after(1)),
      expected: ["Page 1", "Page 2", "Page 3"],
    },
  ])("moves a page among its siblings, $name", ({ op, expected }) => {
    expect(titles(applyPending(base, [op]).tree, inSpace(1))).toEqual(expected);
  });

  it("takes the pages below along, and moves a page out to the top of a space", () => {
    const { tree } = applyPending(base, [move(4, space(2), first)]);
    expect(titles(tree, inSpace(2))).toEqual(["Page 4"]);
    expect(titles(tree, inPage(4))).toEqual(["Page 6"]);
    expect(tree.byId.get(page(4))).toMatchObject({
      parent_page_id: null,
      space_id: testId("SpaceId", 1),
    });
    expect(tree.byId.get(page(4))?.space_id).toBe(testId("SpaceId", 2));
    expect(tree.ancestors(page(6)).map((n) => n.title)).toEqual(["Page 4"]);
  });

  it("moves a shared page to a place of its own", () => {
    const { tree } = applyPending(base, [move(7, below(2), last)]);
    expect(titles(tree, shared)).toEqual(["Plum"]);
    expect(titles(tree, inPage(2))).toEqual(["Kiwi"]);
  });

  it.each([
    { name: "into a page an event removed meanwhile", op: move(3, below(99), last) },
    { name: "next to a page that is gone", op: move(3, space(1), before(99)) },
    { name: "next to a page that is somewhere else", op: move(3, space(1), after(6)) },
    { name: "into itself", op: move(1, below(1), last) },
    { name: "below a page of its own", op: move(1, below(6), last) },
    { name: "next to itself", op: move(2, space(1), before(2)) },
    { name: "of a page that is gone", op: move(99, space(1), first) },
  ])("ignores a move $name", ({ op }) => {
    const { tree, pending } = applyPending(base, [op]);
    expect(tree).toBe(base);
    expect(pending.size).toBe(0);
  });

  it("applies what is pending in the order it was asked for", () => {
    const { tree } = applyPending(base, [
      move(3, below(1), first),
      move(2, below(3), last),
      { op: "rename", page: page(2), title: "Two" },
      move(5, below(3), before(2)),
    ]);
    expect(titles(tree, inSpace(1))).toEqual(["Page 1"]);
    expect(titles(tree, inPage(1))).toEqual(["Page 3", "Page 4"]);
    expect(titles(tree, inPage(3))).toEqual(["Page 5", "Two"]);
  });

  it("shows a new page where it was asked for, marked as not made yet", () => {
    const fresh = placeholder(base, below(1), "");
    const { tree, pending } = applyPending(base, [
      { op: "create", node: fresh, parent: below(1), order: after(4) },
    ]);
    expect(tree.childrenOf(inPage(1)).map((n) => n.id)).toEqual([page(4), fresh.id, page(5)]);
    expect(pending.get(fresh.id)).toBe("create");
    expect(fresh).toMatchObject({ parent_page_id: page(1), space_id: null });
    expect(fresh.space_id).toBe(testId("SpaceId", 1));
    expect(fresh.sort_key).toBeNull();
  });

  it("ignores a new page in a page that is gone", () => {
    const fresh = placeholder(base, below(1), "");
    const gone = patchTree(base, [], [page(1)]);
    expect(
      applyPending(gone, [{ op: "create", node: fresh, parent: below(1), order: last }]).tree,
    ).toBe(gone);
  });

  it("keeps a page that is on its way to the trash, and marks it", () => {
    const { tree, pending } = applyPending(base, [{ op: "trash", pages: [page(1)] }]);
    expect(tree).toBe(base);
    expect(pending.get(page(1))).toBe("trash");
    expect(applyPending(base, [{ op: "trash", pages: [page(99)] }]).pending.size).toBe(0);
  });

  it("changes nothing in the tree it was given", () => {
    applyPending(base, [move(3, below(1), first), { op: "rename", page: page(1), title: "One" }]);
    expect(titles(base, inSpace(1))).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(titles(base, inPage(1))).toEqual(["Page 4", "Page 5"]);
  });

  it("shows the same once the server's answer is in the tree", () => {
    const op = move(3, below(1), after(4));
    const answered = patchTree(base, [aChild(3, 1, { sort_key: testPosition("0000045") })], []);
    expect(titles(applyPending(answered, [op]).tree, inPage(1))).toEqual(
      titles(applyPending(base, [op]).tree, inPage(1)),
    );
  });
});
