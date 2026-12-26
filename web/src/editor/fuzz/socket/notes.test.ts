import { expect, it } from "vitest";

import type { ClockRange } from "../../collab/rescue";
import { Notes } from "./notes";
import type { Typed } from "./unseen";

const typed = (text: string, clock: number): Typed[] =>
  text.split("").map((unit, at) => ({ clock: clock + at, unit }));

/** What of the notes is still open after the claim. */
function left(notes: [string, number][], claim: ClockRange[], added: [string, number][]): string[] {
  const book = new Notes();
  for (const [text, clock] of notes) {
    const unseen = { id: "", client: 1, links: "", blockId: null, after: null, indent: 0 };
    book.add({ ...unseen, units: typed(text, clock) }, 1);
  }
  book.settle(
    1,
    claim,
    added.flatMap(([text, clock]) => typed(text, clock)),
    2,
  );
  return book.takeOver(3, () => true).map(({ units }) => units.map(({ unit }) => unit).join(""));
}

it("a text that was put back is not looked for among what its author types anew", () => {
  const claim = [
    [0, 3],
    [3, 3],
  ] as const;
  const notes: [string, number][] = [
    ["w1;", 0],
    ["w2;", 3],
  ];
  expect(left(notes, [...claim], [["w2;w10;", 10]])).toEqual(["w1;"]);
  expect(left(notes, [...claim], [["w2;w1;", 10]])).toEqual([]);
});

it("what was typed in the middle of a lost text has to be named too", () => {
  const notes: [string, number][] = [
    ["hello world", 0],
    ["big ", 11],
  ];
  const added: [string, number][] = [["hello big world", 20]];
  const parts: ClockRange[] = [
    [0, 6],
    [11, 4],
    [6, 5],
  ];
  expect(left(notes, parts, added)).toEqual([]);
  expect(
    left(
      notes,
      [
        [0, 11],
        [11, 4],
      ],
      added,
    ),
  ).toEqual([]);
  expect(left(notes, [[0, 11]], added)).toEqual(["hello world", "big "]);
});

it("a letter that somebody deleted on purpose from a text that was put back does not hide the rest", () => {
  // The note of "x" is gone, and the page names it because it is in the text it has put back.
  const notes: [string, number][] = [
    ["ab", 0],
    ["cd", 3],
  ];
  const added: [string, number][] = [["abxcd", 20]];
  expect(left(notes, [[0, 5]], added)).toEqual([]);
  expect(
    left(
      notes,
      [
        [0, 2],
        [3, 2],
      ],
      [["axbcd", 20]],
    ),
  ).toEqual(["ab"]);
});
