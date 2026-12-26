import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { idOf } from "../flat/model";
import { caret, caretAt, closePagesAfterEach, openPage, press, shown, typeText } from "./testing";

closePagesAfterEach();

function typed(text: string, lines: readonly string[] = [""], at: [number, number] = [0, 0]) {
  const page = openPage(lines);
  caretAt(page, at);
  typeText(page, text);
  return page;
}

describe("Markdown at the start of a line", () => {
  it.each([
    ["# ", "heading:", { level: 1 }],
    ["## ", "heading:", { level: 2 }],
    ["### ", "heading:", { level: 3 }],
    ["- ", "bulleted:", {}],
    ["* ", "bulleted:", {}],
    ["1. ", "numbered:", { start: null }],
    ["7. ", "numbered:", { start: 7 }],
    ["[] ", "todo:", { checked: null }],
    ["[ ] ", "todo:", { checked: null }],
    ["[x] ", "todo:", { checked: true }],
    ["> ", "toggle:", {}],
    ['" ', "quote:", {}],
    ["```", "codeBlock:", {}],
  ])("%s makes the block and takes the signs away", (signs, expected, attrs) => {
    const page = typed(signs);
    expect(shown(page)).toEqual([expected]);
    expect(page.editor.state.doc.firstChild?.attrs).toMatchObject(attrs);
    expect(caret(page)).toEqual([0, 0]);
  });

  it("keeps the block and the text behind the signs", () => {
    const page = typed("# ", ["title"]);
    expect(shown(page)).toEqual(["heading:title"]);
    expect(idOf(page.editor.state.doc.child(0))).toBe("b0");
  });

  it.each(["--- ", "*** ", "—- "])("%s makes a divider above the line with its space", (signs) => {
    const page = typed(signs, ["a", ""], [1, 0]);
    expect(shown(page)).toEqual(["a", "divider:", ""]);
    expect(caret(page)).toEqual([2, 0]);
  });

  it.each(["---", "***", "—-"])("%s makes a divider with Enter, which adds no line", (signs) => {
    const page = typed(signs, ["a", ""], [1, 0]);
    expect(shown(page)).toEqual(["a", signs]);
    press(page, "Enter");
    expect(shown(page)).toEqual(["a", "divider:", ""]);
    expect(caret(page)).toEqual([2, 0]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["a", signs]);
  });

  it("lets three stars begin words that are bold and italic", () => {
    expect(shown(typed("***bold italic***"))).toEqual(["***bold italic***"]);
    expect(shown(typed("---x"))).toEqual(["---x"]);
  });

  it("is plain text in the middle of a line, and in code", () => {
    expect(shown(typed("# ", ["ab"], [0, 1]))).toEqual(["a# b"]);
    expect(shown(typed("# ", ["codeBlock:"]))).toEqual(["codeBlock:# "]);
  });

  it("turns a line of any kind: an item of a list becomes a to-do", () => {
    expect(shown(typed("[] ", ["bulleted:milk"]))).toEqual(["todo:milk"]);
    expect(shown(typed("- ", ["heading:"]))).toEqual(["bulleted:"]);
  });

  it("is taken back by one undo, which leaves what was typed, and by Backspace, which leaves none", () => {
    const page = typed("## ");
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["## "]);
    const again = typed("- ");
    press(again, "Backspace");
    expect(shown(again)).toEqual([""]);
  });

  it("is a step of its own between what was typed before it and what is typed behind it", () => {
    const page = typed("first");
    const undo = () => {
      act(() => {
        page.editor.commands.undo();
      });
    };
    press(page, "Enter");
    typeText(page, "- ");
    typeText(page, "item");
    expect(shown(page)).toEqual(["first", "bulleted:item"]);
    undo();
    expect(shown(page)).toEqual(["first", "bulleted:"]);
    // The list goes, and the signs that were typed for it are there again.
    undo();
    expect(shown(page)).toEqual(["first", "- "]);
    undo();
    expect(shown(page)).toEqual([""]);
    act(() => {
      page.editor.commands.redo();
      page.editor.commands.redo();
    });
    expect(shown(page)).toEqual(["first", "bulleted:"]);
  });
});
