import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";

import type { Action } from "./actions";
import { groupsOf, switcherRows, withoutGone, type Found, type Groups } from "./rows";

const found = (n: number, changes: Partial<Found> = {}): Found => ({
  page: aNode(n),
  marks: [],
  also: null,
  path: [],
  visited: null,
  ...changes,
});
const action = (id: Action["id"]): Action => ({
  id,
  label: id,
  words: "",
  effect: "opens",
  run: () => undefined,
});
const none: Groups = { recent: [], favourites: [], pages: [], actions: [] };

const listed = (groups: Partial<Groups>) =>
  switcherRows({ ...none, ...groups }).map((row) => `${row.group}:${row.key.slice(-2)}`);

describe("the rows of the switcher", () => {
  it.each<[string, Partial<Groups>, string[]]>([
    ["nothing", {}, []],
    [
      "each group in its place, whatever order they are given in",
      {
        actions: [action("trash")],
        pages: [found(3)],
        favourites: [found(2)],
        recent: [found(1)],
      },
      ["recent:01", "favourites:02", "pages:03", "actions:sh"],
    ],
    [
      "a favourite that was opened lately only among the recent pages",
      { recent: [found(1), found(2)], favourites: [found(2), found(3)] },
      ["recent:01", "recent:02", "favourites:03"],
    ],
    [
      "a page once, also when its own group names it twice",
      { pages: [found(4), found(5), found(4)] },
      ["pages:04", "pages:05"],
    ],
    [
      "actions after the pages, each once",
      { pages: [found(1)], actions: [action("new_page"), action("theme"), action("theme")] },
      ["pages:01", "actions:ge", "actions:me"],
    ],
  ])("lists %s", (_, groups, expected) => {
    expect(listed(groups)).toEqual(expected);
  });

  it("keeps the order inside a group as it was given", () => {
    expect(listed({ pages: [found(9), found(2), found(5)] })).toEqual([
      "pages:09",
      "pages:02",
      "pages:05",
    ]);
  });

  it("carries what a row shows", () => {
    const visited = aNode(1).updated_at;
    const [row] = switcherRows({
      ...none,
      recent: [found(1, { marks: [0, 4], path: ["Engineering"], visited })],
    });
    expect(row).toEqual({
      kind: "page",
      group: "recent",
      key: aNode(1).id,
      page: aNode(1),
      marks: [0, 4],
      also: null,
      path: ["Engineering"],
      visited,
    });
  });

  it("names the groups with rows, in order, for the headings", () => {
    const rows = switcherRows({ ...none, pages: [found(1), found(2)], actions: [action("trash")] });
    expect(groupsOf(rows).map(({ id, rows: own }) => [id, own.length])).toEqual([
      ["pages", 2],
      ["actions", 1],
    ]);
  });
});

describe("a page that is gone for the reader", () => {
  const rows = switcherRows({
    ...none,
    recent: [found(1)],
    pages: [found(2), found(3)],
    actions: [action("trash")],
  });

  it("leaves the rows, and the actions stay", () => {
    const still = new Set([aNode(1).id, aNode(3).id]);
    const left = withoutGone(rows, (id) => still.has(id));
    expect(left.map(({ key }) => key)).toEqual([aNode(1).id, aNode(3).id, "action:trash"]);
  });

  it("gives the same list back when nothing is gone, so that nothing is drawn again", () => {
    expect(withoutGone(rows, () => true)).toBe(rows);
  });
});
