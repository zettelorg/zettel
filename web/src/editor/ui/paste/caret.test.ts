import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { readBlocks } from "../../flat/model";
import { caretAt, closePagesAfterEach, openPage, shown, typeText, type OpenPage } from "../testing";
import { paste, pastePlain } from "./testing";

closePagesAfterEach();

/** What copying the blocks from `first` to `last` puts on the clipboard. */
function copied({ editor }: OpenPage, first: number, last = first): string {
  const blocks = readBlocks(editor.state.doc);
  const slice = editor.state.doc.slice(blocks[first]?.pos ?? 0, blocks[last]?.end ?? 0);
  return editor.view.serializeForClipboard(slice).dom.innerHTML;
}

/** Pastes at the caret, types a letter, and gives the page. */
function pasted(page: OpenPage, html: string, at: [number, number]): string[] {
  caretAt(page, at);
  paste(page, html);
  typeText(page, "X");
  return shown(page);
}

describe("after whole blocks are pasted, the next letter", () => {
  it("goes to the end of the pasted text, above a block of text", () => {
    const page = openPage(["copy me", "", "next"]);
    expect(pasted(page, copied(page, 0), [1, 0])).toEqual(["copy me", "copy meX", "next"]);
  });

  it("goes to the end of the pasted text, above a picture and above a divider", () => {
    const page = openPage(["copy me", "", "image:", "divider:"]);
    expect(pasted(page, copied(page, 0), [1, 0])).toEqual([
      "copy me",
      "copy meX",
      "image:",
      "divider:",
    ]);
    const other = openPage(["copy me", "", "divider:", "last"]);
    expect(pasted(other, copied(other, 0), [1, 0])).toEqual([
      "copy me",
      "copy meX",
      "divider:",
      "last",
    ]);
  });

  it("goes to the end of the last of several pasted blocks, at the end of the page", () => {
    const page = openPage(["heading:one", "two", ""]);
    expect(pasted(page, copied(page, 0, 1), [2, 0])).toEqual([
      "heading:one",
      "two",
      "heading:one",
      "twoX",
    ]);
  });

  it("goes into the text below a pasted picture or file, which has none itself", () => {
    const page = openPage(["image:", "file:", "", "below"]);
    expect(pasted(page, copied(page, 0), [2, 0])).toEqual(["image:", "file:", "image:", "Xbelow"]);
  });

  it("gets a line of its own below a file that is pasted as the last block", () => {
    const page = openPage(["file:", "end"]);
    const texts = pasted(page, copied(page, 0), [1, 3]);
    expect(texts.at(-1)).toBe("X");
    expect(texts.filter((line) => line === "file:")).toHaveLength(2);
    expect(texts).toContain("end");
  });

  it("is in a line that one undo takes away together with what was pasted", () => {
    const page = openPage(["file:", "end"]);
    const html = copied(page, 0);
    caretAt(page, [1, 3]);
    typeText(page, "!");
    paste(page, html);
    expect(shown(page)).toEqual(["file:", "end!", "file:", ""]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["file:", "end!"]);
    act(() => {
      page.editor.commands.redo();
    });
    expect(shown(page)).toEqual(["file:", "end!", "file:", ""]);
  });

  it("goes into the last cell's text of a pasted table", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    paste(page, "<table><tr><th>a</th><th>b</th></tr><tr><td>c</td><td>d</td></tr></table>");
    typeText(page, "X");
    const cells = page.editor.state.doc
      .child(0)
      .children.flatMap((row) => row.children.map((cell) => cell.textContent));
    expect(cells).toEqual(["a", "b", "c", "dX"]);
  });
});

describe("after a paste into a line, the next letter", () => {
  it("follows pasted text and pasted words of HTML", () => {
    const page = openPage(["one two"]);
    caretAt(page, [0, 3]);
    pastePlain(page, " and");
    typeText(page, "X");
    expect(shown(page)).toEqual(["one andX two"]);
    paste(page, "<span>more</span>");
    typeText(page, "Y");
    expect(shown(page)).toEqual(["one andXmoreY two"]);
  });

  it("follows the last line of pasted lines of text", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    pastePlain(page, "first\n\nsecond");
    typeText(page, "X");
    expect(shown(page)).toEqual(["first", "secondX"]);
  });
});
