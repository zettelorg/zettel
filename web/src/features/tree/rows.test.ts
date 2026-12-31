import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";
import { atTop } from "@/test/pages";

import { buildTree, parentKey } from "./model";
import { flatten, type Row } from "./rows";
import { aChild, aDetached, aNode, aSpace, inPage, inSpace, manyNodes, shared } from "./testing";

const me = testId("UserId", 1);
const team = aSpace(1, { name: "Engineering" });
const mine = aSpace(2, { name: "Ana", kind: { kind: "private", owner: me } });
const sections = { spaces: [team, mine], me };
const keys = (...parents: Parameters<typeof parentKey>[0][]) => new Set(parents.map(parentKey));

/** One line per row: its indent as dots, its name, and whether it is open (v), closed (>) or a leaf. */
function drawn(rows: readonly Row[]): string[] {
  const twists = { open: " v", closed: " >", none: "" };
  return rows.map((row) => {
    switch (row.kind) {
      case "label":
        return `# ${row.text}`;
      case "group":
        return `${row.name}${twists[row.twist]}`;
      case "page":
        return `${".".repeat(row.indent)}${row.node.title}${twists[row.twist]}`;
    }
  });
}

describe("flatten", () => {
  const tree = buildTree([
    aNode(1),
    aChild(2, 1),
    aChild(3, 2),
    aNode(4),
    aNode(5, atTop(mine.id)),
    aChild(6, 5, { in_space_id: mine.id }),
    aDetached(7, { title: "From Ben" }),
  ]);

  it("lists the spaces with their pages, then the private space, then what was shared", () => {
    expect(drawn(flatten(tree, sections, new Set()))).toEqual([
      "# Spaces",
      "Engineering v",
      ".Page 1 >",
      ".Page 4",
      "Private v",
      "Page 5 >",
      "Shared with me v",
      "From Ben",
    ]);
  });

  it("shows the pages of an open page, however deep", () => {
    expect(drawn(flatten(tree, sections, keys(inPage(1), inPage(2), inPage(5))))).toEqual([
      "# Spaces",
      "Engineering v",
      ".Page 1 v",
      "..Page 2 v",
      "...Page 3",
      ".Page 4",
      "Private v",
      "Page 5 v",
      ".Page 6",
      "Shared with me v",
      "From Ben",
    ]);
  });

  it("hides what is in a closed space, and in a closed section", () => {
    expect(drawn(flatten(tree, sections, keys(inSpace(1), shared, inPage(1))))).toEqual([
      "# Spaces",
      "Engineering >",
      "Private v",
      "Page 5 >",
      "Shared with me >",
    ]);
  });

  it("gives each row its level, its place among its siblings and their number", () => {
    const rows = flatten(tree, sections, keys(inPage(1)));
    const aria = rows.flatMap((row) =>
      row.kind === "label" ? [] : [`${row.key} ${row.level} ${row.posinset}/${row.setsize}`],
    );
    expect(aria).toEqual([
      `${parentKey(inSpace(1))} 1 1/3`,
      `${parentKey(inPage(1))} 2 1/2`,
      `${parentKey(inPage(2))} 3 1/1`,
      `${parentKey(inPage(4))} 2 2/2`,
      `${parentKey(inSpace(2))} 1 2/3`,
      `${parentKey(inPage(5))} 2 1/1`,
      `shared 1 3/3`,
      `${parentKey(inPage(7))} 2 1/1`,
    ]);
  });

  it("says what each page is in", () => {
    const rows = flatten(tree, sections, keys(inPage(1)));
    const parents = rows.flatMap((row) => (row.kind === "page" ? [row.parent] : []));
    expect(parents).toEqual([inSpace(1), inPage(1), inSpace(1), inSpace(2), shared]);
  });

  it("leaves out the heading without a team space, and the section without shared pages", () => {
    const own = flatten(buildTree([aNode(5, atTop(mine.id))]), { spaces: [mine], me }, new Set());
    expect(drawn(own)).toEqual(["Private v", "Page 5"]);
  });

  it("shows a space without pages as a leaf", () => {
    expect(drawn(flatten(buildTree([]), { spaces: [team], me }, new Set()))).toEqual([
      "# Spaces",
      "Engineering",
    ]);
  });

  it("orders team spaces by position, and names another person's private space", () => {
    const other = aSpace(3, { name: "Ben", kind: { kind: "private", owner: testId("UserId", 2) } });
    const first = aSpace(4, { name: "Atlas", sort_key: aSpace(0).sort_key });
    const rows = flatten(buildTree([]), { spaces: [other, mine, team, first], me }, new Set());
    expect(drawn(rows)).toEqual([
      "# Spaces",
      "Atlas",
      "Engineering",
      "Private",
      "# No pages yet. Only you see them.",
      "Ben",
    ]);
  });

  it("does not call Private empty when some pages are not in the tree", () => {
    const cut = flatten(buildTree([aNode(1)]), { ...sections, isCut: true }, new Set());
    expect(drawn(cut)).toEqual(["# Spaces", "Engineering v", ".Page 1", "Private"]);
  });

  it("never lists a page twice when pages name each other as parent", () => {
    const loop = buildTree([aNode(1), aChild(2, 3), aChild(3, 2)]);
    expect(drawn(flatten(loop, sections, keys(inPage(2), inPage(3))))).toEqual([
      "# Spaces",
      "Engineering v",
      ".Page 1",
      "Private",
      "# No pages yet. Only you see them.",
    ]);
  });

  // Without a clock, which other work on the machine would upset: what looks at every page for every page takes
  // minutes here, and runs into the limit of a test. How long a person waits is measured in `e2e/perf.spec.ts`.
  it("lists 100,000 open pages, each looked at a few times", () => {
    const nodes = manyNodes(100_000);
    const open = new Set(nodes.map((node) => parentKey({ in: "page", page_id: node.id })));
    expect(flatten(buildTree(nodes), sections, open)).toHaveLength(100_000 + 4);
  });
});
