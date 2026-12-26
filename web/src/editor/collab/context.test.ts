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
  ["one| two", "one, two", "one,| two"],
  ["o|ne", "👍👍 one", "👍👍 o|ne"],
  ["aaaa|aaaa", "aaaaaaaa", "aaaa|aaaa"],
  ["one| two", "one", "one|"],
  ["one| two", " two", "| two"],
  ["one two|", "three", "three|"],
  ["o|ne", "👍👍", "👍|👍"],
  ["|", "text", "|text"],
  ["one X| two three", "two three", "|two three"],
  ["one two X| three", "one two", "one two|"],
  ["one 👍|", "🌅 one", "🌅 one|"],
])("the place in %s is in %s at %s", (from, to, expected) => {
  expect(found(from, to)).toBe(expected);
});
