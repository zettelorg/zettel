import { expect, it } from "vitest";

import { closeClientsAfterEach, Pair, runAt } from "../fuzz/pair";
import { after, caretOf, pageAfter, pageOf, schema, selecting, shownPage } from "../fuzz/page";
import { block } from "../fuzz/seed";
import { turnInto } from "./turnInto";

closeClientsAfterEach();

it("changes every selected block that has text, and only those", () => {
  const page = selecting(pageOf("a", "divider:", ">heading:b", "codeBlock:c", "d"), [0, 0], [3, 1]);
  expect(pageAfter(page, turnInto({ kind: "todo" }))).toEqual(
    ["todo:a", "divider:", "todo:b", "todo:c", "d"].map((line, index) =>
      index === 2 ? `>${line}` : line,
    ),
  );
});

it("sets the level of a heading", () => {
  const heading = after(pageOf("a"), turnInto({ kind: "heading", level: 2 }));
  expect(heading?.doc.firstChild?.attrs).toMatchObject({ kind: "heading", level: 2 });
});

it("makes code of text and back, with the same id, indent and caret", () => {
  const content = [
    schema.text("a", [schema.mark("bold")]),
    schema.node("hardBreak"),
    schema.node("pageLink", { pageId: "p1" }),
  ];
  const start = pageOf("x", ">y");
  const page = selecting(start.apply(start.tr.insert(4, content)), [1, 2]);
  const code = after(page, turnInto({ kind: "code" }));
  expect(code && shownPage(code)).toEqual(["x", ">codeBlock:a\nzettel:page/p1y"]);
  expect(code && caretOf(code)).toEqual(["b1", 2]);
  const text = code && after(code, turnInto({ kind: "quote" }));
  expect(text?.doc.lastChild?.toJSON()).toMatchObject({
    attrs: { id: "b1", indent: 1, kind: "quote" },
    content: [{ text: "a" }, { type: "hardBreak" }, { text: "zettel:page/p1y" }],
  });
  expect(text && caretOf(text)).toEqual(["b1", 2]);
});

it("does not apply to code that stays code, or without a block that has text", () => {
  expect(pageAfter(pageOf("codeBlock:a"), turnInto({ kind: "code" }))).toBeNull();
});

it("two people turning a block into two things leave one block", () => {
  const pair = new Pair([block("x", "text")], { without: ["mergeGuard"] });
  runAt(pair.a, 0, 0, turnInto({ kind: "heading", level: 1 }));
  runAt(pair.b, 0, 0, turnInto({ kind: "todo" }));
  expect(["heading:text", "todo:text"]).toContain(pair.merged());
});
