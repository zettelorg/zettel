import { describe, expect, it } from "vitest";

import { fromFirstMark, marked } from "./marks";

const shown = (title: string, marks: number[]) =>
  marked(title, marks)
    .map(({ text, mark }) => (mark ? `[${text}]` : text))
    .join("");

describe("a title with what the index found in it", () => {
  it.each<[string, number[], string]>([
    ["Budget plan", [], "Budget plan"],
    ["Budget plan", [0, 6], "[Budget] plan"],
    ["Save acknowledgements", [5, 8], "Save [ack]nowledgements"],
    ["🎉 Café budget", [3, 7, 8, 14], "🎉 [Café] [budget]"],
    ["Budget plan", [7, 11], "Budget [plan]"],
    // Ranges the title does not have, as after a rename that the index has not heard of yet.
    ["Plan", [0, 6], "[Plan]"],
    ["Plan", [9, 12], "Plan"],
    ["Budget plan", [0, 6, 3, 8], "[Budget] plan"],
    ["Budget plan", [6, 6], "Budget plan"],
    ["Budget plan", [0, 6, 7], "[Budget] plan"],
  ])("%o with %o", (title, marks, expected) => {
    expect(shown(title, marks)).toBe(expected);
  });
});

describe("a long title whose match lies far from its start", () => {
  const long =
    "Minutes of the quarterly meeting of the allotment society about the new water pipes";
  const at = (word: string) => [long.indexOf(word), long.indexOf(word) + word.length];
  const deep = `${"x".repeat(60)}budget`;

  it.each<[string, number[], string]>([
    // Near the start nothing is cut: the row cuts the end by itself.
    [long, at("quarterly"), `Minutes of the [quarterly]${long.slice(24)}`],
    ["Budget plan", [7, 11], "Budget [plan]"],
    [long, [], long],
    // Far from it, the title begins a word or two before the match.
    [long, at("pipe"), "…new water [pipe]s"],
    [
      long,
      [...at("allotment"), ...at("pipe")],
      "…of the [allotment] society about the new water [pipe]s",
    ],
    // One long word has no start nearby: it is cut where the match is near.
    [deep, [60, 66], `…${"x".repeat(12)}[budget]`],
    // A range the title does not have, as after a rename.
    ["Plan", [90, 96], "Plan"],
  ])("%o with %o", (title, marks, expected) => {
    const part = fromFirstMark(title, marks);
    const text = marked(part.title, part.marks)
      .map(({ text: piece, mark }) => (mark ? `[${piece}]` : piece))
      .join("");
    expect(`${part.cut ? "…" : ""}${text}`).toBe(expected);
  });

  it("does not cut between the two halves of a character", () => {
    const part = fromFirstMark(`a${"🎉".repeat(20)}xbudget`, [42, 48]);
    expect(part.title).toBe(`${"🎉".repeat(6)}xbudget`);
    expect(part.marks).toEqual([13, 19]);
  });
});
