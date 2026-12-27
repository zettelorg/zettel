import { describe, expect, it } from "vitest";

import type { Favorite, RecentPage } from "@/api/types";
import { buildTree } from "@/features/tree";
import { testId, testTime } from "@/test/ids";
import { aNode, aSpace, testPosition } from "@/test/pages";

import type { Sources } from "@/features/home";

import { foundByTitle, RECENT_SHOWN, resting } from "./found";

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
      { id: renamed.id, name: null, marks: [0, 6], guessed: false },
      { id: aNode(1).id, name: null, marks: [0, 6], guessed: false },
    ]);
    expect(pages).toEqual([
      { page: renamed, marks: [0, 6], also: null, path: ["Engineering"], visited: null },
      {
        page: aNode(1, { title: "Budget" }),
        marks: [0, 6],
        also: null,
        path: ["Engineering"],
        visited: null,
      },
    ]);
  });

  it("shows the other name that was found, with the marks in it, and none in the title", () => {
    const leave = aNode(3, { title: "Annual leave", other_names: ["Time off", "Vacation"] });
    const [row] = foundByTitle(sources(leave), [
      { id: leave.id, name: 1, marks: [0, 3], guessed: false },
    ]);
    expect(row).toMatchObject({ marks: [], also: { name: "Vacation", marks: [0, 3] } });
    // The index may be a moment behind the page: a name that is gone marks nothing.
    const [late] = foundByTitle(sources(leave), [
      { id: leave.id, name: 5, marks: [0, 3], guessed: false },
    ]);
    expect(late).toMatchObject({ marks: [0, 3], also: null });
  });

  it("leaves out a hit whose page is not in the tree any more", () => {
    expect(
      foundByTitle(sources(aNode(1)), [{ id: aNode(9).id, name: null, marks: [], guessed: false }]),
    ).toEqual([]);
  });
});
