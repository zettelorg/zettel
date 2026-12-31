import { describe, expect, it } from "vitest";

import { buildTree } from "@/features/tree";
import { testId } from "@/test/ids";
import { aChild, aDetached, aNode, aSpace, atTop } from "@/test/pages";

import { pathOf, shortPath, type Sources } from "./place";

const me = testId("UserId", 1);
const spaces = [
  aSpace(1, { name: "Engineering" }),
  aSpace(2, { name: "Ana", kind: { kind: "private", owner: me } }),
];
const sources = (...pages: ReturnType<typeof aNode>[]): Sources => ({
  tree: buildTree(pages),
  spaces,
  me,
});

describe("where a page is, for the right of its row", () => {
  it("names the space and the pages above, outermost first", () => {
    const from = sources(aNode(1, { title: "Architecture" }), aChild(2, 1), aChild(3, 2));
    expect(pathOf(from, aChild(3, 2))).toEqual(["Engineering", "Architecture", "Page 2"]);
    expect(pathOf(from, aNode(1))).toEqual(["Engineering"]);
  });

  it("calls the reader's own space Private", () => {
    const own = aNode(1, atTop(testId("SpaceId", 2)));
    expect(pathOf(sources(own), own)).toEqual(["Private"]);
  });

  it("names only what the reader can open: a page below something hidden starts at itself", () => {
    // Page 2 is below a page that is not in the reader's tree, so the server calls it detached.
    const shared = aDetached(2, { title: "Shared plan" });
    const from = sources(shared, aChild(3, 2));
    expect(pathOf(from, aChild(3, 2))).toEqual(["Shared with me", "Shared plan"]);
    expect(pathOf(from, shared)).toEqual(["Shared with me"]);
  });

  it("names the space of a page whose parent is not in the tree", () => {
    // Page 2 can be opened, and is not here: the tree has no rows of a database, for one.
    const below = aChild(3, 2);
    expect(pathOf(sources(below), below)).toEqual(["Engineering"]);
  });

  it("does not name a space the reader cannot open", () => {
    const elsewhere = aNode(1, { ...atTop(null), sort_key: null });
    expect(pathOf(sources(elsewhere), elsewhere)).toEqual(["Shared with me"]);
  });

  it("says Untitled for a page above that has no title", () => {
    const from = sources(aNode(1, { title: "" }), aChild(2, 1));
    expect(pathOf(from, aChild(2, 1))).toEqual(["Engineering", "Untitled"]);
  });

  it.each([
    [["a"], "a"],
    [["a", "b", "c"], "a / b / c"],
    [["a", "b", "c", "d", "e"], "a / … / e"],
  ])("cuts %o in the middle", (path, shown) => {
    expect(shortPath(path)).toBe(shown);
  });
});
