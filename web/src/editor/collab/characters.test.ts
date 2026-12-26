import { expect, it } from "vitest";

import { charactersOf, sizeOf } from "./characters";
import { nodeUnit } from "./inlinePieces";

it.each([
  ["emoji that share their first half", "😀😁", ["😀", "😁"]],
  ["an emoji of several ones", "a👨‍👩‍👧b", ["a", "👨‍👩‍👧", "b"]],
  ["flags, of which the letters are shared", "🇩🇪🇫🇷", ["🇩🇪", "🇫🇷"]],
  ["a skin colour", "👍🏽", ["👍🏽"]],
  ["accents that are written on their own", "e\u0301e", ["e\u0301", "e"]],
  ["plain letters", "Über 日本", Array.from("Über 日本")],
])("takes together what is one character: %s", (_name, text, expected) => {
  const characters = charactersOf(text.split(""));
  expect(characters).toEqual(expected);
  expect(sizeOf(characters)).toBe(text.length);
});

it("leaves a page link one unit, and takes nothing over it", () => {
  const link = nodeUnit("pageLink", { pageId: "p" });
  const characters = charactersOf(["e", link, "\u0301", "x"]);
  expect(characters[1]).toBe(link);
  expect(sizeOf(characters)).toBe(4);
});
