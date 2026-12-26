import { expect, it } from "vitest";

import { align } from "./align";

/** The second text, with what was found in it in capitals. */
function found(wanted: string, present: string, start = 0): string {
  const places = new Set(
    align(
      wanted.split(""),
      present.split(""),
      Array.from(wanted, () => 1),
      start,
    ),
  );
  return Array.from(present, (char, at) => (places.has(at) ? char.toUpperCase() : char)).join("");
}

it.each([
  ["abc", "abc", 0, "ABC"],
  ["abc", "xaybzc", 0, "xAyBzC"],
  ["the cat", "teh cattle the cat", 0, "teh cattle THE CAT"],
  ["abc", "abc abc abc", 4, "abc ABC abc"],
  ["abc", "xyz", 0, "xyz"],
  ["", "abc", 0, "abc"],
])("finds %s in %s", (wanted, present, start, expected) => {
  expect(found(wanted, present, start)).toBe(expected);
});
