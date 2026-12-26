import { expect, it } from "vitest";

import { select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, Pair } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

it.each([
  ["accents", "e\u0301", "a\u0301", "o\u0301"],
  ["skin colours", "\u{1f44b}\u{1f3fd}", "\u{1f44d}\u{1f3fd}", "\u{1f44f}\u{1f3fd}"],
  ["flags", "\u{1f1e9}\u{1f1ea}", "\u{1f1f8}\u{1f1ea}", "\u{1f1f0}\u{1f1ea}"],
  ["families", "\u{1f468}\u200d\u{1f467}", "\u{1f469}\u200d\u{1f467}", "\u{1f9d1}\u200d\u{1f467}"],
])(
  "two people who write another character at once leave both of them whole: %s",
  (_n, old, one, other) => {
    const outcome = [["wholeCharacters"] as const, []].map((without) => {
      const pair = new Pair([block("x", old)], { without });
      for (const [person, text] of [
        [pair.a, one],
        [pair.b, other],
      ] as const) {
        select(person, 0, 0, old.length);
        person.editor.view.dispatch(person.editor.state.tr.insertText(text));
        stopCapturing(person);
      }
      return pair.merged();
    });
    expect(outcome[1]).toBe(`${one}${other}`);
    expect(outcome[0]).not.toBe(outcome[1]);
  },
);

it("shows what was typed into a table that somebody else gives a column", () => {
  // Two faces, of which the first half is the same.
  const [old, typed] = ["\u{1f62d}", "\u{1f600}!"];
  const pair = new Pair([{ ...block("x", `${old}b`), table: true }]);
  type(pair.a, 0, 0, typed);
  select(pair.b, 0, 0);
  expect(pair.b.editor.commands.addColumnAfter()).toBe(true);
  pair.sync();
  // The next edit writes what the page shows.
  type(pair.a, 0, 0, "x");
  expect(pair.merged()).toContain(`x${typed}${old}`);
});

it("two people who write another character into one cell at once leave both of them whole", () => {
  const pair = new Pair([{ ...block("x", "eb"), table: true }]);
  type(pair.a, 0, 1, "\u0301");
  stopCapturing(pair.a);
  pair.sync();
  for (const [person, letter] of [
    [pair.a, "a\u0301"],
    [pair.b, "o\u0301"],
  ] as const) {
    select(person, 0, 0, 2);
    person.editor.view.dispatch(person.editor.state.tr.insertText(letter));
    stopCapturing(person);
  }
  expect(pair.merged()).toBe("tableCell:a\u0301o\u0301 | tableCell:b");
});
