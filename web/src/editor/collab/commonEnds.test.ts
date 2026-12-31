import { describe, expect, it, vi } from "vitest";

import { Rng } from "../fuzz/rng";
import { charactersOf } from "./characters";
import { commonEnds, type Ends } from "./commonEnds";

/** Counts the letters that are put together to characters, which costs much more than to compare them. */
vi.mock(import("./characters"), async (original) => {
  const characters = await original();
  return { ...characters, charactersOf: vi.fn(characters.charactersOf) };
});

const ANY: Ends = [Infinity, Infinity];

/** The same by reading both texts whole, which nobody can do at every key. */
function plainly(old: string, now: string, [first, last]: Ends): Ends {
  const [before, after] = [old, now].map((text) => charactersOf(text.split("")));
  const same = (one: readonly string[] = [], other: readonly string[] = [], most: number) => {
    let size = 0;
    for (const [index, character] of one.entries()) {
      if (character !== other[index] || size + character.length > most) break;
      size += character.length;
    }
    return size;
  };
  const start = same(before, after, first);
  const left = Math.min(old.length, now.length) - start;
  return [start, same(before?.toReversed(), after?.toReversed(), Math.min(left, last))];
}

const PIECES = [
  "a",
  "b",
  " ",
  "a",
  ".",
  "é",
  "e\u0301",
  "\u0301",
  "👋🏽",
  "👍🏽",
  "\u{1f3fd}",
  "🇩🇪",
  "🇸🇪",
  "🇪",
  "👨‍👧",
  "\u200d",
  "한",
  "\u1112\u1161",
  "ש",
  "שׁ",
  "漢",
];

describe("what two texts begin and end with", () => {
  it("is what it is when both are read whole, for any letters, accents, flags and faces", () => {
    const rng = new Rng(1);
    const some = (count: number) => Array.from({ length: rng.int(count) }, () => rng.pick(PIECES));
    for (let turn = 0; turn < 4000; turn++) {
      const [before, behind] = [some(6), some(6)].map((part) => part.join(""));
      const [old, now] = [some(3), some(3)].map((part) => `${before}${part.join("")}${behind}`);
      if (old === undefined || now === undefined) throw new Error("There are two");
      const most: Ends = rng.chance(0.5) ? ANY : [rng.int(8), rng.int(8)];
      expect([old, now, ...commonEnds(old, now, most)]).toEqual([
        old,
        now,
        ...plainly(old, now, most),
      ]);
    }
  });

  it.each([
    ["letters", "a".repeat(200_000), "b"],
    ["words with accents and faces", "naïve cafe\u0301 👋🏽 한국 ".repeat(10_000), "\u0301"],
  ])(
    "puts no more letters together in a long text than in a short one: %s",
    (_what, long, typed) => {
      vi.mocked(charactersOf).mockClear();
      const at = long.length / 2;
      commonEnds(long, `${long.slice(0, at)}${typed}${long.slice(at)}`, [at, at]);
      commonEnds(long, `${typed}${long}`, ANY);
      commonEnds(long, `${long}${typed}`, ANY);
      const looked = vi
        .mocked(charactersOf)
        .mock.calls.reduce((sum, [units]) => sum + units.length, 0);
      expect(looked).toBeLessThan(200);
    },
  );
});
