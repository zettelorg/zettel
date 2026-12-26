import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";
import { aPage, aSpace, ana } from "@/test/sharing";

import { crumbsAbove, trail, type Crumb } from "./crumbs";

const crumb = (name: string): Crumb => ({ key: name, name, page: null });
const names = (crumbs: readonly Crumb[]) => crumbs.map(({ name }) => name);

describe("what stands above a page in its breadcrumbs", () => {
  const roadmap = aPage({
    id: testId("PageId", 9),
    title: "Roadmap",
    placement: { at: "root" },
  }).node;
  const year = aPage({
    id: testId("PageId", 8),
    title: "",
    placement: { at: "child", parent_id: roadmap.id },
  }).node;

  it("starts with the space and goes on with the pages above, outermost first", () => {
    const above = crumbsAbove([roadmap, year], roadmap, [aSpace()], ana);
    expect(names(above)).toEqual(["General", "Roadmap", "Untitled"]);
    expect(above.map(({ page }) => page?.id ?? null)).toEqual([null, roadmap.id, year.id]);
  });

  it("calls the reader's own private space what the sidebar calls it", () => {
    const mine = aSpace({ kind: { kind: "private", owner: ana }, name: "Ana" });
    expect(names(crumbsAbove([], roadmap, [mine], ana))).toEqual(["Private"]);
  });

  it("starts at the page itself when the reader may not know what it is in", () => {
    const detached = { ...roadmap, placement: { at: "detached" } as const };
    expect(crumbsAbove([], detached, [aSpace()], ana)).toEqual([]);
    const hiddenSpace = { ...roadmap, space_id: null };
    expect(crumbsAbove([], hiddenSpace, [aSpace()], ana)).toEqual([]);
    expect(crumbsAbove([], roadmap, [], ana)).toEqual([]);
  });

  it("starts at the outermost page the reader can open when that one is detached", () => {
    const top = { ...roadmap, placement: { at: "detached" } as const };
    expect(names(crumbsAbove([top, year], top, [aSpace()], ana))).toEqual(["Roadmap", "Untitled"]);
  });
});

describe("which breadcrumbs are drawn", () => {
  const above = ["General", "Roadmap", "2027", "Q1"].map(crumb);

  it("draws them all while there is room", () => {
    expect(trail(above, 4)).toEqual({ first: above, hidden: [], last: [] });
    expect(trail([], 0)).toEqual({ first: [], hidden: [], last: [] });
  });

  it("folds the middle away, and keeps the outermost and the nearest", () => {
    const { first, hidden, last } = trail(above, 3);
    expect(names(first)).toEqual(["General"]);
    expect(names(hidden)).toEqual(["Roadmap"]);
    expect(names(last)).toEqual(["2027", "Q1"]);
  });

  it("keeps the nearest when there is room for one", () => {
    const { first, hidden, last } = trail(above, 1);
    expect(first).toEqual([]);
    expect(names(hidden)).toEqual(["General", "Roadmap", "2027"]);
    expect(names(last)).toEqual(["Q1"]);
  });

  it("folds everything away on a narrow screen, where only the page itself has room", () => {
    expect(trail(above, 0)).toEqual({ first: [], hidden: above, last: [] });
  });
});
