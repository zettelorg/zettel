import { describe, expect, it } from "vitest";

import { buildTree } from "@/features/tree";
import { testTime } from "@/test/ids";
import { aChild, aNode } from "@/test/pages";

import { titleChanges } from "./titles";

describe("what the index of titles is told about a change of the tree", () => {
  const before = buildTree([aNode(1), aNode(2), aNode(3)]);

  it("a new title, a new time of the last edit, and a new page", () => {
    const renamed = aNode(1, { title: "Budget" });
    const edited = aNode(2, { updated_at: testTime("2026-12-24T09:00:00Z") });
    const after = buildTree([renamed, edited, aNode(3), aNode(4)]);
    expect(titleChanges(before, after)).toEqual({
      changed: [renamed, edited, aNode(4)],
      removed: [],
    });
  });

  it("a page that is gone", () => {
    expect(titleChanges(before, buildTree([aNode(1), aNode(3)]))).toEqual({
      changed: [],
      removed: [aNode(2).id],
    });
  });

  it("nothing about a page that only moved, or got an icon", () => {
    const after = buildTree([aNode(1), aChild(2, 1), aNode(3, { icon: "🌱" })]);
    expect(titleChanges(before, after)).toEqual({ changed: [], removed: [] });
  });
});
