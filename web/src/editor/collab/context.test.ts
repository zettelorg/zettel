import { expect, it } from "vitest";

import { contextAt, findPlace } from "./context";

const units = (text: string) => text.split("");
/** Marks the place that was at `|` in one text in another one. */
function found(from: string, to: string): string {
  const { at } = findPlace(units(to), contextAt(units(from.replace("|", "")), from.indexOf("|")));
  return `${to.slice(0, at)}|${to.slice(at)}`;
}

it.each([
  ["one| two", "one two", "one| two"],
  ["one| two", "PS one two", "PS one| two"],
  ["one| two", "one, two", "one|, two"],
  ["ab|cd", "abXcYd", "ab|XcYd"],
  ["ab X| c", "ab YZ c", "ab |YZ c"],
  ["abc xyz|", "xyz abc", "xyz| abc"],
  ["o|ne", "👍👍 one", "👍👍 o|ne"],
  ["aaaa|aaaa", "aaaaaaaa", "aaaa|aaaa"],
  ["one| two", "one", "one|"],
  ["one| two", " two", "| two"],
  ["one two|", "three", "three|"],
  ["o|ne", "👍👍", "👍👍|"],
  ["|", "text", "text|"],
  ["Anna will do| it", "The report is ready", "The report is ready|"],
  ["see you to|day", "see you tomorrow", "see you tomorrow|"],
  ["wo|rd", "a word", "a wo|rd"],
  ["|all of it", "is new", "|is new"],
  // What is left of the line is all there is.
  ["|gone since, but the end", "the end", "|the end"],
  ["the start, and more|", "the start", "the start|"],
  ["|三凫下", "下", "|下"],
  ["one| XX two three", "two three", "|two three"],
  ["|abcd", "aXXbcd", "|aXXbcd"],
  ["abcd|", "abcXd", "abcXd|"],
  ["one two X| three", "one two", "one two|"],
  ["one 👍|", "🌅 one", "🌅 one|"],
  // The letter with its accent is another one.
  ["e|x", "e\u0301", "e\u0301|"],
])("the place in %s is in %s at %s", (from, to, expected) => {
  expect(found(from, to)).toBe(expected);
});

it("the surroundings of a place begin and end with a whole character", () => {
  const [accented, flag] = ["e\u0301", "\u{1f1e9}\u{1f1ea}"];
  const [before, after] = [accented + "a".repeat(31), "a".repeat(31) + flag];
  const context = contextAt(units(`--${before}${after}--`), 2 + before.length);
  expect(context.before.join("")).toBe(before);
  expect(context.after.join("")).toBe(after);
});
