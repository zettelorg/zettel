import { describe, expect, it } from "vitest";

import { found } from "./meaning-testing";
import { durationWords, foundWords, readNumbers, unfitWords } from "./meaning-words";

describe("the words", () => {
  it.each([
    ["", undefined],
    [" ", undefined],
    ["1024", 1024],
    ["1,024", 1024],
    ["1.024", 1024],
    ["1 024", 1024],
    ["31", null],
    ["4097", null],
    ["many", null],
    [",", null],
  ])("read %j as %j numbers", (typed, count) => {
    expect(readNumbers(typed)).toBe(count);
  });

  it("say of other languages how many wrong pages there were", () => {
    const words = (wrong_in_others: number) => foundWords({ ...found, wrong_in_others }, found)[2];
    expect(words(0)).toBe(
      "In other languages than English it showed no wrong pages (of 14 questions).",
    );
    expect(words(11)).toBe(
      "In other languages than English it showed wrong pages for 11 of 14 questions.",
    );
  });

  it.each([
    [1, "about a minute"],
    [45, "about 45 minutes"],
    [190, "about 3 hours"],
    [60 * 72, "about 3 days"],
  ])("%d minutes are %s", (minutes, words) => {
    expect(durationWords(minutes)).toBe(words);
  });

  it.each([
    [{ why: "numbers", numbers: 7 }, "7 numbers"],
    [{ why: "reads_too_little" }, "leaves out the end"],
    [{ why: "tells_nothing_apart" }, "no nearer"],
    [{ why: "problem", problem: { why: "key_unreadable" } }, "ZETTEL_SECRET_KEY"],
    [{ why: "problem", problem: { why: "no_address" } }, "is none"],
    [{ why: "problem", problem: { why: "other_model" } }, "Another model answers"],
    [{ why: "problem", problem: { why: "other_numbers", numbers: 9 } }, "9 numbers"],
  ] as const)("explain %o", (reason, words) => {
    expect(unfitWords(reason)).toContain(words);
  });
});
