import { expect, it } from "vitest";

import { testId } from "@/test/ids";
import { random } from "@/test/random";

import { FEW, few } from "./few";
import type { ShownSet } from "../rows/shown";
import { type Line, linesOf } from "./lines";

const row = (n: number, set = "all"): Line => ({
  is: "row",
  key: `${set}/${n}`,
  set,
  id: testId("PageId", n),
});
const make = (set = "all"): Line => ({ is: "new", key: `${set}/new`, set });
const head = (set: string): Line => ({
  is: "group",
  key: `${set}/group`,
  set,
  group: { group: set, value: "", name: set, count: 1, next: null },
  isFolded: false,
});
const keys = (lines: readonly Line[]) => lines.map(({ key }) => key);
const none = new Set<string>();

it("has all of a short table", () => {
  const lines = [row(1), row(2), make()];
  expect(few(lines, none, 3)).toBe(lines);
});

it("ends with the line for a new row, and has what the person is at", () => {
  const lines = [row(1), row(2), row(3), row(4), row(5), make()];
  expect(keys(few(lines, none, 2))).toEqual(["all/1", "all/2", "all/new"]);
  expect(keys(few(lines, new Set(["all/4"]), 2))).toEqual(["all/1", "all/2", "all/4", "all/new"]);
});

it("does not end with the name of a group alone", () => {
  const lines = [head("a"), row(1, "a"), make("a"), head("b"), row(2, "b"), make("b")];
  expect(keys(few(lines, none, 4))).toEqual(["a/group", "a/1", "a/new"]);
});

it("keeps the names of groups that are folded or have no rows, for each is all of its group", () => {
  const lines = ["a", "b", "c", "d"].map(head);
  expect(keys(few(lines, none, 3))).toEqual(["a/group", "b/group", "c/group"]);
  expect(keys(few([...lines, row(1, "d")], none, 4))).toEqual(["a/group", "b/group", "c/group"]);
});

/** Up to 30 groups with few rows or none, some of them folded, for somebody who can make rows or not. */
function anyGroups(seed: number) {
  const next = random(seed);
  const upTo = (most: number) => Math.floor(next() * (most + 1));
  const share = next();
  const sets = Array.from({ length: 1 + upTo(29) }, (_, n): ShownSet => {
    const key = `g${n}`;
    const ids = Array.from({ length: upTo(3) }, (__, at) => testId("PageId", n * 100 + at + 1));
    const missing = upTo(1) * upTo(20);
    const count = ids.length + missing;
    return {
      key,
      group: { group: key, value: "", name: key, count, next: null },
      count,
      ids,
      missing,
      tail: [],
    };
  });
  const folded = sets.map(({ key }) => key).filter(() => next() < share);
  return linesOf({ sets, folded, mayAdd: next() < 0.5 });
}

it.each(Array.from({ length: 500 }, (_, seed) => seed))(
  "shows something of any groups, and no name that is cut off from its rows (%i)",
  (seed) => {
    const all = anyGroups(seed);
    const shown = few(all, none);
    // The first lines as they are. At most one is left out: a name whose rows are all behind the end.
    expect(shown.length).toBeGreaterThanOrEqual(Math.min(all.length, FEW - 1));
    expect(shown.length).toBeLessThanOrEqual(FEW + 1);
    const ends = shown.at(-1)?.is === "new" && shown.at(-1) === all.at(-1) ? 1 : 0;
    const first = shown.slice(0, shown.length - ends);
    expect(first).toEqual(all.slice(0, first.length));
    const last = first.at(-1);
    const after = all[first.length];
    if (last?.is === "group") expect(after?.set).not.toBe(last.set);
    if (first.length < Math.min(all.length - ends, FEW)) {
      expect(after?.is).toBe("group");
      expect(all[first.length + 1]?.set).toBe(after?.set);
    }
  },
);

/** The name of the group above each row that is drawn, where it is not its own. */
const strangers = (shown: readonly Line[]) =>
  shown.filter((line, at) => {
    const above = shown.slice(0, at).findLast(({ is }) => is === "group");
    return line.is !== "group" && above?.set !== line.set;
  });

it("has the name of its group above a row that is kept behind the others", () => {
  const lines = [head("a"), row(1, "a"), head("b"), row(2, "b"), head("c"), row(3, "c")];
  const shown = few(lines, new Set(["b/2", "c/3"]), 2);
  expect(keys(shown)).toEqual(["a/group", "a/1", "b/group", "b/2", "c/group", "c/3"]);
  expect(keys(few(lines, new Set(["c/3"]), 2))).toEqual(["a/group", "a/1", "c/group", "c/3"]);
});

it.each(Array.from({ length: 500 }, (_, seed) => seed))(
  "draws every row below the name of its own group, also those that are kept (%i)",
  (seed) => {
    const next = random(seed + 1000);
    const all = anyGroups(seed);
    const kept = new Set(all.filter(() => next() < 0.15).map(({ key }) => key));
    const shown = few(all, kept);
    expect(strangers(shown)).toEqual([]);
    // In their order, each once, and with everything that is kept.
    expect(shown).toEqual(all.filter((line) => shown.includes(line)));
    expect([...kept].filter((key) => !keys(shown).includes(key))).toEqual([]);
  },
);
