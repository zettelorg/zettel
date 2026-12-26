import { describe, expect, it } from "vitest";

import type { Favorite, RecentPage } from "@/api/types";
import { buildTree } from "@/features/tree";
import { testId, testTime } from "@/test/ids";
import { aChild, aDetached, aNode, aSpace, testPosition } from "@/test/pages";

import { foundByTitle, pathOf, RECENT_SHOWN, resting, shortPath, type Sources } from "./found";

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
const visit = (n: number, minutesAgo = n): RecentPage => ({
  page_id: testId("PageId", n),
  visited_at: testTime(new Date(Date.UTC(2026, 11, 25, 12, -minutesAgo)).toISOString()),
  score_milli: 1000,
});
const favourite = (n: number): Favorite => ({
  page_id: testId("PageId", n),
  position: testPosition(`a${n}`),
});

describe("where a page is, for the right of its row", () => {
  it("names the space and the pages above, outermost first", () => {
    const from = sources(aNode(1, { title: "Architecture" }), aChild(2, 1), aChild(3, 2));
    expect(pathOf(from, aChild(3, 2))).toEqual(["Engineering", "Architecture", "Page 2"]);
    expect(pathOf(from, aNode(1))).toEqual(["Engineering"]);
  });

  it("calls the reader's own space Private", () => {
    const own = aNode(1, { space_id: testId("SpaceId", 2) });
    expect(pathOf(sources(own), own)).toEqual(["Private"]);
  });

  it("names only what the reader can open: a page below something hidden starts at itself", () => {
    // Page 2 is below a page that is not in the reader's tree, so the server calls it detached.
    const shared = aDetached(2, { title: "Shared plan" });
    const from = sources(shared, aChild(3, 2));
    expect(pathOf(from, aChild(3, 2))).toEqual(["Shared with me", "Shared plan"]);
    expect(pathOf(from, shared)).toEqual(["Shared with me"]);
  });

  it("does not name a space the reader cannot open", () => {
    const elsewhere = aNode(1, { space_id: null, position: null });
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

describe("before anything is typed", () => {
  const pages = Array.from({ length: 12 }, (_, n) => aNode(n + 1));

  it("lists the pages opened last, newest first, with the time", () => {
    const recent = Array.from({ length: 12 }, (_, n) => visit(n + 1));
    const groups = resting(sources(...pages), recent, []);
    expect(groups.recent).toHaveLength(RECENT_SHOWN);
    expect(groups.recent[0]).toMatchObject({
      page: aNode(1),
      visited: recent[0]?.visited_at,
      path: ["Engineering"],
      marks: [],
    });
  });

  it("starts with the page before the one on screen", () => {
    const recent = [visit(1), visit(2), visit(3)];
    const groups = resting(sources(...pages), recent, [], aNode(1).id);
    expect(groups.recent.map(({ page }) => page.id)).toEqual([aNode(2).id, aNode(3).id]);
  });

  it("lists the favourites in the person's order", () => {
    const groups = resting(sources(...pages), [], [favourite(3), favourite(1)]);
    expect(groups.favourites.map(({ page }) => page.id)).toEqual([aNode(3).id, aNode(1).id]);
  });

  it("leaves out what the reader can no longer open, and fills up from the next", () => {
    const recent = Array.from({ length: 12 }, (_, n) => visit(n + 1));
    const groups = resting(sources(...pages.slice(2)), recent, [favourite(1), favourite(5)]);
    expect(groups.recent.map(({ page }) => page.id)).toEqual(
      pages.slice(2, 2 + RECENT_SHOWN).map(({ id }) => id),
    );
    expect(groups.favourites.map(({ page }) => page.id)).toEqual([aNode(5).id]);
  });
});

describe("the pages a text finds", () => {
  it("keeps the order and the marks of the index, and takes the title from the tree", () => {
    const renamed = aNode(2, { title: "Budget 2027" });
    const from = sources(aNode(1, { title: "Budget" }), renamed);
    const pages = foundByTitle(from, [
      { id: renamed.id, marks: [0, 6] },
      { id: aNode(1).id, marks: [0, 6] },
    ]);
    expect(pages).toEqual([
      { page: renamed, marks: [0, 6], path: ["Engineering"], visited: null },
      { page: aNode(1, { title: "Budget" }), marks: [0, 6], path: ["Engineering"], visited: null },
    ]);
  });

  it("leaves out a hit whose page is not in the tree any more", () => {
    expect(foundByTitle(sources(aNode(1)), [{ id: aNode(9).id, marks: [] }])).toEqual([]);
  });
});
