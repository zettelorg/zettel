import type { Command } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { after, caretOf, pageAfter, pageOf, selecting, shownPage } from "../fuzz/page";
import { joinBackward, joinForward, splitBlock } from "./text";

/** The page after a command with the caret at an offset of a block, and where the caret is then. */
function outcome(lines: string[], at: [number, number], command: Command) {
  const state = after(selecting(pageOf(...lines), at), command);
  return state && { page: shownPage(state), caret: caretOf(state) };
}

describe("Enter", () => {
  it.each([
    ["in the middle", ["a", "bold"], [1, 2], ["a", "bo", "ld"]],
    [
      "in a list item, whose children follow the second half",
      ["todo:ab", ">c"],
      [0, 1],
      ["todo:a", "todo:b", ">c"],
    ],
    [
      "at the end of a heading goes on with a paragraph",
      ["heading:ab"],
      [0, 2],
      ["heading:ab", ""],
    ],
    [
      "at the end of a toggle goes on below it",
      ["toggle:ab", ">c"],
      [0, 2],
      ["toggle:ab", ">", ">c"],
    ],
    [
      "in an empty child item leaves one level",
      ["bulleted:a", ">bulleted:"],
      [1, 0],
      ["bulleted:a", "bulleted:"],
    ],
    ["in an empty item leaves the list", ["bulleted:a", "bulleted:"], [1, 0], ["bulleted:a", ""]],
    ["in an empty paragraph adds another", ["a", ""], [1, 0], ["a", "", ""]],
  ] as const)("%s", (_name, lines, [block, offset], expected) => {
    expect(outcome([...lines], [block, offset], splitBlock)?.page).toEqual(expected);
  });

  it("at the start of a block puts one above, so the text stays where others type", () => {
    const state = selecting(pageOf("todo:ab"), [0, 0]);
    const done = state.apply(state.tr.setNodeAttribute(0, "checked", true));
    const split = after(done, splitBlock);
    expect(split && shownPage(split)).toEqual(["todo:", "todo:ab"]);
    expect(
      split?.doc.children.map(({ attrs }): unknown[] => [attrs["id"], attrs["checked"]]),
    ).toEqual([
      [null, null],
      ["b0", true],
    ]);
  });

  it("gives the number a list begins with to the first half only", () => {
    const start = pageOf("numbered:ab");
    const state = start.apply(start.tr.setNodeAttribute(0, "start", 5));
    const starts = [0, 1].map((offset) =>
      after(selecting(state, [0, offset]), splitBlock)?.doc.children.map(
        ({ attrs }): unknown => attrs["start"],
      ),
    );
    expect(starts).toEqual([
      [5, null],
      [5, null],
    ]);
  });

  it("replaces a selection, and leaves code to the code block", () => {
    const selected = selecting(pageOf("abc", "def"), [0, 1], [1, 1]);
    expect(pageAfter(selected, splitBlock)).toEqual(["a", "ef"]);
    expect(outcome(["codeBlock:ab"], [0, 1], splitBlock)).toBeNull();
  });
});

describe("Backspace at the start of a block", () => {
  it.each([
    ["drops the formatting first", ["a", ">todo:b"], [1, 0], ["a", ">b"], ["b1", 0]],
    ["makes text of code", ["codeBlock:b"], [0, 0], ["b"], ["b0", 0]],
    ["then the indent, with the children", ["a", ">b", ">>c"], [1, 0], ["a", "b", ">c"], ["b1", 0]],
    [
      "then joins, and the children stay below their text",
      ["a", ">x", "b", ">c"],
      [2, 0],
      ["a", ">xb", ">>c"],
      ["b1", 1],
    ],
    ["joins with code", ["codeBlock:a", "b"], [1, 0], ["codeBlock:ab"], ["b0", 1]],
    ["takes the place of an empty block", ["heading:", "b", ">c"], [1, 0], ["b", ">c"], ["b1", 0]],
    ["removes a divider", ["a", "divider:", "b"], [2, 0], ["a", "b"], ["b2", 0]],
  ] as const)("%s", (_name, lines, [block, offset], page, caret) => {
    expect(outcome([...lines], [block, offset], joinBackward)).toEqual({ page, caret });
  });

  it("does nothing elsewhere", () => {
    expect(outcome(["a", "b"], [1, 1], joinBackward)).toBeNull();
    expect(outcome(["a"], [0, 0], joinBackward)).toBeNull();
  });
});

describe("Delete at the end of a block", () => {
  it.each([
    [
      "joins with the next, whose children move up",
      ["a", ">b", ">>c"],
      [0, 1],
      ["ab", ">c"],
      ["b0", 1],
    ],
    [
      "in an empty block lets the next take its place",
      ["", "heading:b"],
      [0, 0],
      ["heading:b"],
      ["b1", 0],
    ],
  ] as const)("%s", (_name, lines, [block, offset], page, caret) => {
    expect(outcome([...lines], [block, offset], joinForward)).toEqual({ page, caret });
  });

  it("does nothing elsewhere", () => {
    expect(outcome(["ab", "c"], [0, 1], joinForward)).toBeNull();
    expect(outcome(["ab"], [0, 2], joinForward)).toBeNull();
  });
});
