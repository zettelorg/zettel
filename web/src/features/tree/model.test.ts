import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { buildTree, parentOf, patchTree, subtreesOf, type Tree, type TreeParent } from "./model";
import {
  aChild,
  aDetached,
  aNode,
  inPage,
  inSpace,
  manyNodes,
  shared,
  testPosition,
} from "./testing";
import { atTop } from "@/test/pages";

const titles = (tree: Tree, parent: TreeParent) => tree.childrenOf(parent).map((n) => n.title);

describe("buildTree", () => {
  it("puts each page below what it is in", () => {
    const tree = buildTree([
      aNode(1),
      aChild(2, 1),
      aChild(3, 2),
      aNode(4, atTop(testId("SpaceId", 2))),
    ]);
    expect(titles(tree, inSpace(1))).toEqual(["Page 1"]);
    expect(titles(tree, inPage(1))).toEqual(["Page 2"]);
    expect(titles(tree, inPage(2))).toEqual(["Page 3"]);
    expect(titles(tree, inSpace(2))).toEqual(["Page 4"]);
    expect(tree.byId.size).toBe(4);
  });

  it.each([
    { name: "plain", positions: ["b0", "a0", "c0"], order: ["a0", "b0", "c0"] },
    // By code unit, as the server compares: upper case comes before lower case, and "a0" before "a00".
    { name: "mixed case", positions: ["a0", "Z0", "B0"], order: ["B0", "Z0", "a0"] },
    { name: "prefixes", positions: ["a0a", "a0", "a00"], order: ["a0", "a00", "a0a"] },
    { name: "digits", positions: ["100", "90", "10"], order: ["10", "100", "90"] },
  ])("sorts siblings by their sort keys, by code unit: $name", ({ positions, order }) => {
    const nodes = positions.map((position, n) =>
      aNode(n + 1, { sort_key: testPosition(position), title: position }),
    );
    expect(titles(buildTree(nodes), inSpace(1))).toEqual(order);
  });

  it("sorts pages with one sort key by id, so the order never depends on the order of arrival", () => {
    const position = testPosition("a0");
    const nodes = [
      aNode(3, { sort_key: position }),
      aNode(1, { sort_key: position }),
      aNode(2, { sort_key: position }),
    ];
    expect(titles(buildTree(nodes), inSpace(1))).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(titles(buildTree(nodes.toReversed()), inSpace(1))).toEqual([
      "Page 1",
      "Page 2",
      "Page 3",
    ]);
  });

  it.each([
    { name: "a detached page", node: aDetached(1) },
    {
      name: "a detached page of a space the reader can open",
      node: aDetached(1, { in_space_id: testId("SpaceId", 1) }),
    },
    {
      name: "a page at the top of a hidden space",
      node: aNode(1, { ...atTop(null), sort_key: null }),
    },
    { name: "a detached page of a hidden space", node: aDetached(1, { in_space_id: null }) },
  ])("lists $name under what was shared", ({ node }) => {
    const tree = buildTree([node]);
    expect(tree.childrenOf(shared)).toEqual([node]);
    expect(parentOf(node)).toEqual(shared);
  });

  it("orders what was shared by title, since those pages have no sort key", () => {
    const tree = buildTree([
      aDetached(1, { title: "pears" }),
      aDetached(2, { title: "Apples" }),
      aDetached(3, { title: "apples 10" }),
      aDetached(4, { title: "apples 9" }),
      aNode(5, { ...atTop(null), sort_key: null, title: "Bread" }),
    ]);
    expect(titles(tree, shared)).toEqual(["Apples", "apples 9", "apples 10", "Bread", "pears"]);
  });

  it("keeps a page of a hidden space below its parent when the parent can be read", () => {
    const tree = buildTree([
      aDetached(1, { in_space_id: null }),
      aChild(2, 1, { in_space_id: null }),
    ]);
    expect(titles(tree, inPage(1))).toEqual(["Page 2"]);
    expect(titles(tree, shared)).toEqual(["Page 1"]);
  });

  it("lists nothing for a parent without pages", () => {
    expect(buildTree([]).childrenOf(inSpace(9))).toEqual([]);
  });
});

describe("ancestors", () => {
  const tree = buildTree([
    aNode(1),
    aChild(2, 1),
    aChild(3, 2),
    aDetached(4),
    aChild(5, 4),
    aChild(6, 99),
  ]);
  const above = (n: number) => tree.ancestors(testId("PageId", n)).map((node) => node.title);

  it.each([
    { name: "a page at the top has none", page: 1, expected: [] },
    { name: "outermost first", page: 3, expected: ["Page 1", "Page 2"] },
    { name: "a detached page starts at itself", page: 4, expected: [] },
    { name: "below a detached page", page: 5, expected: ["Page 4"] },
    { name: "a parent that is not loaded ends the path", page: 6, expected: [] },
    { name: "an unknown page has none", page: 77, expected: [] },
  ])("$name", ({ page, expected }) => {
    expect(above(page)).toEqual(expected);
  });

  it("ends on pages that name each other as parent", () => {
    const loop = buildTree([aChild(1, 2), aChild(2, 1)]);
    expect(loop.ancestors(testId("PageId", 1)).length).toBeLessThanOrEqual(2);
  });
});

describe("patchTree", () => {
  const start = buildTree([aNode(1), aNode(2), aChild(3, 1), aChild(4, 1)]);

  it("replaces a page where it is", () => {
    const next = patchTree(start, [aNode(2, { title: "Renamed" })], []);
    expect(titles(next, inSpace(1))).toEqual(["Page 1", "Renamed"]);
    expect(titles(start, inSpace(1))).toEqual(["Page 1", "Page 2"]);
  });

  it("moves a page to its new parent and place there", () => {
    const next = patchTree(start, [aChild(2, 1, { sort_key: testPosition("000003a") })], []);
    expect(titles(next, inSpace(1))).toEqual(["Page 1"]);
    expect(titles(next, inPage(1))).toEqual(["Page 3", "Page 2", "Page 4"]);
  });

  it("adds a page it did not have", () => {
    const next = patchTree(start, [aNode(0)], []);
    expect(titles(next, inSpace(1))).toEqual(["Page 0", "Page 1", "Page 2"]);
  });

  it("removes pages, and leaves no empty list behind", () => {
    const next = patchTree(
      start,
      [],
      [testId("PageId", 3), testId("PageId", 4), testId("PageId", 9)],
    );
    expect(next.childrenOf(inPage(1))).toEqual([]);
    expect(next.byId.size).toBe(2);
  });

  it("gives the same tree as building it anew", () => {
    const changed = [aChild(2, 4), aNode(5), aDetached(3, { title: "Loose" })];
    const removed = [testId("PageId", 1)];
    const patched = patchTree(start, changed, removed);
    const built = buildTree([aChild(4, 1), ...changed]);
    for (const parent of [inSpace(1), inPage(1), inPage(4), shared]) {
      expect(patched.childrenOf(parent)).toEqual(built.childrenOf(parent));
    }
    expect([...patched.byId.keys()].sort()).toEqual([...built.byId.keys()].sort());
  });

  it("keeps the lists it did not touch", () => {
    const next = patchTree(start, [aNode(2, { title: "Renamed" })], []);
    expect(next.childrenOf(inPage(1))).toBe(start.childrenOf(inPage(1)));
  });

  it("returns the tree itself when nothing changes", () => {
    expect(patchTree(start, [], [testId("PageId", 9)])).toBe(start);
  });
});

describe("work", () => {
  // Without a clock, which other work on the machine would upset. The time that a person waits is measured in
  // `e2e/perf.spec.ts`.
  it("puts a page into its list without sorting the 10,000 that are in it", () => {
    let looks = 0;
    const siblings = manyNodes(10_000).map((node, at) => {
      const position = testPosition(String(at).padStart(5, "0"));
      return {
        ...node,
        ...atTop(),
        get sort_key() {
          looks += 1;
          return position;
        },
      };
    });
    const tree = buildTree(siblings);
    const one = siblings[5000];
    if (one === undefined) throw new Error("no page");
    looks = 0;
    const next = patchTree(
      tree,
      [{ ...one, title: "Another", sort_key: testPosition("07000") }],
      [],
    );
    // Looking for the place in the middle, and the middle of that, takes 14 comparisons.
    expect(looks).toBeLessThan(100);
    expect(next.byId.get(one.id)?.title).toBe("Another");
  });
});

describe("subtreesOf", () => {
  const page = (n: number) => testId("PageId", n);

  // Whatever goes with a page that is moved or put in the trash: a database lists no rows, and has them.
  it("has every page below a page that the tree holds, the rows of a database among them", () => {
    // 2 is a row that a screen showed, 3 a page below it, which the tree always has.
    const tree = buildTree([aNode(1, { kind: "database" }), aChild(2, 1), aChild(3, 2), aNode(4)]);
    expect(tree.childrenOf(inPage(1))).toEqual([]);
    expect(subtreesOf(tree, [page(1)])).toEqual([page(1), page(2), page(3)]);
    expect(subtreesOf(tree, [page(2)])).toEqual([page(2), page(3)]);
    expect(subtreesOf(tree, [page(4)])).toEqual([page(4)]);
  });

  it("has a page once that is below another one of those it is asked for", () => {
    const tree = buildTree([aNode(1), aChild(2, 1), aChild(3, 2), aNode(4)]);
    expect(subtreesOf(tree, [page(4), page(1), page(2)])).toEqual([4, 1, 2, 3].map(page));
    expect(subtreesOf(tree, [])).toEqual([]);
  });

  it("reads the tree once, however many pages it is asked for", () => {
    const tree = buildTree(Array.from({ length: 200 }, (_, n) => aNode(n + 1)));
    let readings = 0;
    const byId = new Map(tree.byId);
    const values = byId.values.bind(byId);
    byId.values = () => {
      readings += 1;
      return values();
    };
    const pages = [...tree.byId.keys()].slice(0, 100);
    expect(subtreesOf({ ...tree, byId }, pages)).toEqual(pages);
    expect(readings).toBe(1);
  });
});
