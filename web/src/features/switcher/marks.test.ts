import { describe, expect, it } from "vitest";

import { marked } from "./marks";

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
