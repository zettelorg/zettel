import { describe, expect, it } from "vitest";

import { select, type } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks, Pair } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

/** Every pair of marks two people can put on the same words. */
const marks = [
  ["bold", {}],
  ["code", {}],
  ["link", { href: "https://example.org/" }],
  ["color", { text: "rose", background: null }],
  ["comment", { threadId: "t1" }],
] as const;

describe("two people formatting the same words", () => {
  const pairs = marks.flatMap((a, index) =>
    marks.slice(index + 1).map((b) => [`${a[0]} and ${b[0]}`, a, b] as const),
  );

  it.each(pairs)("%s: both apply, and the page goes on", (_name, a, b) => {
    const pair = new Pair([block("x", "words"), block("y", "")]);
    select(pair.a, 0, 0, 5);
    pair.a.editor.commands.setMark(a[0], a[1]);
    select(pair.b, 0, 0, 5);
    pair.b.editor.commands.setMark(b[0], b[1]);
    pair.sync();
    for (const { editor, contentErrors } of [pair.a, pair.b]) {
      expect(contentErrors).toEqual([]);
      const found = editor.state.doc.firstChild?.firstChild?.marks.map((mark) => mark.type.name);
      expect(found?.toSorted()).toEqual([a[0], b[0]].toSorted());
    }
    type(pair.a, 1, 0, "more");
    expect(pair.merged()).toBe("words | more");
  });
});

it("two comments may cover the same words, two links may not", () => {
  const { editor } = openBlocks([block("x", "words")]);
  editor.commands.selectAll();
  for (const threadId of ["t1", "t2"]) editor.commands.setMark("comment", { threadId });
  for (const href of ["https://a.org/", "https://b.org/"])
    editor.commands.setMark("link", { href });
  const found = editor.state.doc.firstChild?.firstChild?.marks ?? [];
  expect(found.map((mark): unknown => mark.attrs["threadId"] ?? mark.attrs["href"])).toEqual(
    expect.arrayContaining(["t1", "t2", "https://b.org/"]),
  );
  expect(found).toHaveLength(3);
});
