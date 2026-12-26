import { describe, expect, it } from "vitest";

import type { PageId, PageNode } from "@/api/types";
import { buildTree, type Tree } from "@/features/tree";
import { testId } from "@/test/ids";
import { aChild, aNode, aSpace } from "@/test/pages";

import { knownIn, type Nameable } from "./choices";
import type { OpenFilter, PickerKind } from "./known";

const kitchen = aNode(1, { title: "Kitchen" });
const tiles = aChild(2, 1, { title: "Kitchen tiles" });
const garden = aNode(3, { title: "Garden" });
const untitled = aNode(4, { title: "" });
const tree = buildTree([kitchen, tiles, garden, untitled]);
const sources = { tree, spaces: [aSpace(1, { name: "Home" })], me: testId("UserId", 1) };
const ios = { id: testId("TagId", 1), name: "iOS" };
const bruno = { id: testId("UserId", 2), name: "Bruno Albrecht" };
const from = (change: Partial<Nameable> = {}) =>
  knownIn({ sources, tags: [ios], people: [bruno], onScreen: null, ...change });
const open = (kind: PickerKind, typed: string): OpenFilter => ({ kind, typed, raw: "", at: 0 });
const offered = (kind: PickerKind, typed: string, known = from()) =>
  known
    .choices(open(kind, typed))
    .map(({ label, hint }) => (hint === null ? label : `${label} (${hint})`));

describe("what a filter that is being typed can become", () => {
  it("is a tag as its owner wrote it, and whoever asks as “Me”", () => {
    expect(offered("tag", "")).toEqual(["iOS"]);
    expect(offered("by", "")).toEqual(["Me", "Bruno Albrecht"]);
    expect(offered("space", "ho")).toEqual(["Home"]);
  });

  it("is a page with where it is, and one without a title by the name such pages have", () => {
    expect(offered("in", "kitchen")).toEqual(["Kitchen (Home)", "Kitchen tiles (Home / Kitchen)"]);
    expect(offered("in", "untitled")).toEqual([]);
    const here = from({ onScreen: untitled.id });
    expect(offered("in", "", here)).toEqual(["Untitled (Home)"]);
  });

  it("is a day by a word, or by a date that was typed", () => {
    const now = () => Date.parse("2026-12-26T10:00:00Z");
    const known = from({ now });
    expect(offered("edited", "y", known)).toEqual([
      "Yesterday (edited:yesterday)",
      "In the last 365 days (edited:year)",
    ]);
    expect(offered("created", "2026-12", known)).toEqual([
      "2026-12-01 to 2026-12-31 (created:2026-12)",
    ]);
    expect(offered("edited", "foo", known)).toEqual([]);
  });
});

describe("whether the list for a kind is there", () => {
  it.each<[Partial<Nameable>, PickerKind, string]>([
    [{}, "tag", "ready"],
    [{ tags: "loading" }, "tag", "loading"],
    [{ tags: "unavailable" }, "tag", "unavailable"],
    [{ people: "loading" }, "by", "loading"],
    // Somebody who may not ask who is here has "me", and that is a list.
    [{ people: "unavailable" }, "by", "ready"],
    [{ sources: null }, "in", "loading"],
    [{ tags: "loading" }, "edited", "ready"],
  ])("%o: %o is %o", (change, kind, state) => {
    expect(from(change).state(kind)).toBe(state);
  });

  it("answers for a name accordingly, and never “none” before the list is there", () => {
    expect(from({ tags: "loading" }).lookup.tag("ios")).toEqual({ found: "loading" });
    expect(from({ tags: "unavailable" }).lookup.tag("ios")).toEqual({ found: "unavailable" });
    expect(from({ people: "unavailable" }).lookup.person("me")).toMatchObject({ found: "one" });
    expect(from({ people: "unavailable" }).lookup.person("bruno")).toEqual({ found: "none" });
  });
});

describe("the page that a written title means", () => {
  it("is the one with that title, or the only one with it in its title", () => {
    const { page } = from().lookup;
    expect(page("kitchen")).toEqual({
      found: "one",
      named: { id: kitchen.id, name: "“Kitchen”" },
      whole: true,
    });
    expect(page("tiles")).toMatchObject({ found: "one", named: { id: tiles.id }, whole: false });
    expect(page("en")).toEqual({ found: "several" });
    expect(page("attic")).toEqual({ found: "none" });
    expect(page("")).toEqual({ found: "none" });
  });

  it("is looked for among all titles once, however often the box is read again", () => {
    class Counted extends Map<PageId, PageNode> {
      walks = 0;

      override values() {
        this.walks += 1;
        return super.values();
      }
    }
    const byId = new Counted(tree.byId);
    const counted: Tree = {
      byId,
      childrenOf: (parent) => tree.childrenOf(parent),
      ancestors: (id) => tree.ancestors(id),
    };
    const { page } = from({ sources: { ...sources, tree: counted } }).lookup;
    for (let key = 0; key < 20; key += 1) expect(page("attic")).toEqual({ found: "none" });
    expect(byId.walks).toBe(1);
    page("cellar");
    expect(byId.walks).toBe(2);
  });
});
