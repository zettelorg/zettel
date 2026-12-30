import type { Command } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { deleteBlocks, moveUp } from "../flat/moving";
import { joinWithAbove, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { select, type } from "../fuzz/client";
import { closeClientsAfterEach, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const blocks = [block("x", "one"), block("y", "two words"), block("z", "three")];

/** Ana's caret is in the second block while Bob does something there. Then she types on. */
function typeOn(command: Command, { typed = "" } = {}) {
  const outcome = [["caretKeeper"] as const, []].map((without) => {
    const pair = new Pair(blocks, { without });
    if (typed === "") select(pair.a, 1, 3);
    else type(pair.a, 1, 3, typed);
    runAt(pair.b, 1, 0, command);
    pair.sync();
    const { view } = pair.a.editor;
    view.dispatch(view.state.tr.insertText("!"));
    return pair.merged();
  });
  return outcome;
}

describe("whoever types goes on in the same text when somebody else", () => {
  it.each<[string, Command, string]>([
    ["turns the block into code", turnInto({ kind: "code" }), "one | codeBlock:two! words | three"],
    ["joins it to the one above", joinWithAbove(1), "onetwo! words | three"],
    ["moves it", moveUp, "two! words | one | three"],
    ["splits it before the caret", splitBlock, "one |  | two! words | three"],
  ])("%s", (_name, command, expected) => {
    expect(typeOn(command)[1]).toBe(expected);
  });

  it("writes something, although the browser has only just moved the caret", () => {
    const pair = new Pair(blocks);
    const { view } = pair.a.editor;
    document.body.append(view.dom);
    view.focus();
    select(pair.a, 1, 5);
    // As Home does it. ProseMirror hears of it later.
    const words = Array.from(view.dom.querySelectorAll("*")).findLast(
      ({ textContent }) => textContent === "two words",
    );
    document.getSelection()?.collapse(words?.firstChild ?? null, 0);
    type(pair.b, 2, 0, "!");
    pair.sync();
    view.dispatch(view.state.tr.insertText("Z"));
    view.dom.remove();
    expect(pair.merged()).toBe("one | Ztwo words | !three");
  });

  it("moves it before the last words have arrived", () => {
    const [bare, kept] = typeOn(turnInto({ kind: "code" }), { typed: " AB" });
    expect(kept).toBe("one | codeBlock:two AB! words | three");
    expect(bare).not.toBe(kept);
  });

  it("joins it to the one above before the last words have arrived", () => {
    expect(typeOn(joinWithAbove(1), { typed: "AB" })[1]).toBe("onetwoAB! words | three");
  });

  it("deletes it", () => {
    expect(typeOn(deleteBlocks)[1]).toBe("one! | three");
  });
});

it("leaves an empty line that somebody deletes for the end of the one above", () => {
  const pair = new Pair([block("x", "one"), block("y", ""), block("z", "three")]);
  select(pair.a, 1, 0);
  runAt(pair.b, 1, 0, deleteBlocks);
  pair.sync();
  pair.a.editor.view.dispatch(pair.a.editor.state.tr.insertText("!"));
  expect(pair.merged()).toBe("one! | three");
});

/** A program writes a line above and changes the end of the one with the caret, all with one change. */
it.each([
  ["ends with the same full stop", "Buy bread."],
  ["says something else", "Buy bread"],
])("stays in its line when a new one above it %s", (_name, added) => {
  const pair = new Pair([block("x", "Top"), block("y", "Remember the milk."), block("z", "End")]);
  select(pair.b, 1, 18);
  const { state, view } = pair.a.editor;
  const line = state.schema.node("textBlock", null, state.schema.text(added));
  const end = state.doc.child(0).nodeSize + state.doc.child(1).nodeSize - 1;
  view.dispatch(state.tr.insertText("!", end - 1, end).insert(state.doc.child(0).nodeSize, line));
  pair.sync({ asBatch: true });
  pair.b.editor.view.dispatch(pair.b.editor.state.tr.insertText("^"));
  expect(pair.merged()).toBe(`Top | ${added} | Remember the milk!^ | End`);
});

it("a selection goes along as a whole", () => {
  const pair = new Pair(blocks);
  select(pair.a, 1, 4, 9);
  runAt(pair.b, 1, 0, turnInto({ kind: "code" }));
  pair.sync();
  const { state } = pair.a.editor;
  expect(state.doc.textBetween(state.selection.from, state.selection.to)).toBe("words");
});

it("goes with an emoji, not with another one that begins with the same half", () => {
  const [emoji, other] = ["\u{1f600}", "\u{1f601}"];
  const pair = new Pair([block("x", "one"), block("y", emoji)]);
  select(pair.a, 1, 0);
  const { state, view } = pair.b.editor;
  const [start, end] = [state.doc.child(0).nodeSize + 1, state.doc.content.size - 1];
  view.dispatch(state.tr.insertText(other, start, end).insertText(emoji, 4));
  pair.sync();
  const { doc, selection } = pair.a.editor.state;
  expect(doc.textBetween(1, selection.from)).toBe("one");
});
