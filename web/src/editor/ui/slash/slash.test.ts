import { act, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { idOf } from "../../flat/model";
import { scroll, stopFrames, textAt } from "../format/testing";
import type { PageDirectory } from "../pages/directory";
import { openMenu } from "../suggest/suggest";
import {
  caret,
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  shown,
  typeText,
  type OpenPage,
} from "../testing";

closePagesAfterEach();
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A workspace without pages: enough for links to pages to be offered. */
const pages: PageDirectory = {
  find: () => null,
  subscribe: () => () => undefined,
  search: () => [],
  href: () => "",
  open: () => undefined,
  createSubpage: () => Promise.reject(new Error("There is no workspace")),
};

const menu = () => screen.queryByRole("listbox", { name: "Blocks" });
const options = () => within(screen.getByRole("listbox")).getAllByRole("option");
const labels = () => options().map((option) => option.querySelector("span.block")?.textContent);
const marked = () => options().find((option) => option.getAttribute("aria-selected") === "true");

/** An empty line, "/" and the words, then Enter. */
function ask(words: string, lines: readonly string[] = [""], at: [number, number] = [0, 0]) {
  const page = openPage(lines, { ui: [{ pages }] });
  caretAt(page, at);
  typeText(page, `/${words}`);
  press(page, "Enter");
  return page;
}

describe("the menu behind /", () => {
  it.each([
    ["text", [""]],
    ["heading 1", ["heading:"]],
    ["h2", ["heading:"]],
    ["heading 3", ["heading:"]],
    ["bulleted", ["bulleted:"]],
    ["numbered", ["numbered:"]],
    ["to-do", ["todo:"]],
    ["toggle", ["toggle:"]],
    ["quote", ["quote:"]],
    ["callout", ["callout:"]],
    ["code", ["codeBlock:"]],
    ["divider", ["divider:", ""]],
  ])("/%s makes the block, in the empty line it was asked in", (words, expected) => {
    const page = ask(words);
    expect(shown(page)).toEqual(expected);
    expect(menu()).toBeNull();
  });

  it("gives a heading its level and a callout its colour", () => {
    expect(ask("heading 3").editor.state.doc.firstChild?.attrs["level"]).toBe(3);
    expect(ask("rose").editor.state.doc.firstChild?.attrs).toMatchObject({
      kind: "callout",
      color: "rose",
    });
  });

  it("changes an empty block by its attributes, so that it stays the block it was", () => {
    const page = ask("todo", ["a", ""], [1, 0]);
    expect(shown(page)).toEqual(["a", "todo:"]);
    expect(idOf(page.editor.state.doc.child(1))).toBe("b1");
    expect(caret(page)).toEqual([1, 0]);
  });

  it("puts the block below a line with text, and below its children", () => {
    const page = ask("heading 2", ["toggle:parent ", ">child", "after"], [0, 7]);
    expect(shown(page)).toEqual(["toggle:parent ", ">child", "heading:", "after"]);
    expect(caret(page)).toEqual([2, 0]);
  });

  it("makes a table of three by three with a header row and the caret in its first cell", () => {
    const page = ask("table", ["a "], [0, 2]);
    const table = page.editor.state.doc.child(1);
    expect(table.type.name).toBe("table");
    expect(table.children.map((row) => row.children.map((cell) => cell.type.name))).toEqual([
      ["tableHeader", "tableHeader", "tableHeader"],
      ["tableCell", "tableCell", "tableCell"],
      ["tableCell", "tableCell", "tableCell"],
    ]);
    const { $head } = page.editor.state.selection;
    expect($head.parent.type.name).toBe("tableHeader");
    expect($head.index(2)).toBe(0);
    // There is a line below it to go on writing in.
    expect(page.editor.state.doc.child(2).type.name).toBe("textBlock");
  });

  it("is found by a part of a name, by another word and by the Markdown for it", () => {
    const page = openPage([""], { ui: [{ pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "/");
    expect(labels()).toContain("Sub-page");
    expect(labels().slice(0, 3)).toEqual(["Text", "Heading 1", "Heading 2"]);
    typeText(page, "h");
    expect(labels()[0]).toBe("Heading 1");
    typeText(page, "2");
    expect(labels()).toEqual(["Heading 2"]);
    press(page, "Escape");
    typeText(page, " /checkbox");
    expect(labels()).toEqual(["To-do list"]);
    press(page, "Escape");
    typeText(page, " /1.");
    expect(labels()[0]).toBe("Numbered list");
  });

  it("is worked with the arrow keys, around both ends, while the focus stays in the text", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, "/head");
    expect(marked()).toHaveTextContent("Heading 1");
    expect(page.editor.view.dom.getAttribute("aria-activedescendant")).toBe(marked()?.id);
    expect(page.editor.view.dom.getAttribute("aria-controls")).toBe(menu()?.id);
    press(page, "ArrowDown");
    expect(marked()).toHaveTextContent("Heading 2");
    press(page, "ArrowUp");
    press(page, "ArrowUp");
    expect(marked()).toHaveTextContent("Heading 3");
    expect(page.editor.view.hasFocus()).toBe(true);
    press(page, "Tab");
    expect(shown(page)).toEqual(["heading:"]);
    expect(page.editor.state.doc.firstChild?.attrs["level"]).toBe(3);
    expect(page.editor.view.dom.hasAttribute("aria-controls")).toBe(false);
    expect(page.editor.view.dom.hasAttribute("aria-activedescendant")).toBe(false);
  });

  it("closes on Escape and leaves what was typed", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, "/he");
    expect(press(page, "Escape")).toBe(true);
    expect(menu()).toBeNull();
    typeText(page, "llo");
    expect(shown(page)).toEqual(["/hello"]);
    expect(menu()).toBeNull();
  });

  it("goes away when the words find nothing any more", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, "/zz");
    expect(menu()).toHaveTextContent("Nothing found");
    typeText(page, "zzz");
    expect(menu()).toBeNull();
    // Enter is an ordinary key again.
    press(page, "Enter");
    expect(shown(page)).toEqual(["/zzzzz", ""]);
  });

  it("is not opened by a slash in a word, in code, or by somebody else's slash", () => {
    const page = openPage(["and", "codeBlock:x"]);
    caretAt(page, [0, 3]);
    typeText(page, "/or");
    expect(menu()).toBeNull();
    caretAt(page, [1, 1]);
    typeText(page, " /");
    expect(menu()).toBeNull();
    const { a, b, sync } = openPair([""]);
    caretAt(a, [0, 0]);
    caretAt(b, [0, 0]);
    typeText(b, "/");
    sync();
    expect(openMenu(a.editor.state)).toBeNull();
    expect(openMenu(b.editor.state)).not.toBeNull();
  });

  it.each([
    ["1 / 2", ["1 / 2", ""]],
    ["km / h", ["km / h", ""]],
    ["black / or", ["black / or", ""]],
    ["see / table", ["see / table", ""]],
  ])(
    "leaves a slash with a space behind it in the sentence: %s and Enter",
    (sentence, expected) => {
      const page = openPage([""], { ui: [{ pages }] });
      caretAt(page, [0, 0]);
      typeText(page, sentence);
      expect(screen.queryByRole("listbox")).toBeNull();
      press(page, "Enter");
      expect(shown(page)).toEqual(expected);
    },
  );

  it.each([
    ["会議", "Han"],
    ["ひらがな", "Hiragana"],
    ["カタカナー", "Katakana"],
    ["これは。", "the full stop of Japanese"],
    ["你好，", "the wide comma of Chinese"],
    ["ภาษาไทย", "Thai"],
  ])("opens right behind %s: %s is written without spaces", (words) => {
    const page = openPage([words]);
    caretAt(page, [0, words.length]);
    typeText(page, "/");
    expect(menu()).not.toBeNull();
    typeText(page, "h2");
    press(page, "Enter");
    expect(shown(page)).toEqual([words, "heading:"]);
  });

  it.each(["and", "1", "한국어", "слово", "a.", "ＡＢ", "１"])(
    "stays closed right behind %s",
    (words) => {
      const page = openPage([words]);
      caretAt(page, [0, words.length]);
      typeText(page, "/");
      expect(screen.queryByRole("listbox")).toBeNull();
    },
  );

  it("goes with its sign when the page scrolls or changes, and hides while the sign is out of view", () => {
    const frames = stopFrames();
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, "/");
    textAt(page, 200);
    scroll();
    frames.next();
    // Below the sign, which is 20 high.
    expect(menu()?.style.top).toBe("226px");
    textAt(page, 400);
    typeText(page, "h");
    frames.next();
    expect(menu()?.style.top).toBe("426px");
    textAt(page, -300);
    scroll();
    frames.next();
    expect(menu()).toBeNull();
    expect(openMenu(page.editor.state)).not.toBeNull();
  });

  it("is never opened by a word that an input method composes, nor worked by its keys", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    const composed = (text: string) => {
      act(() => {
        const { state, view } = page.editor;
        view.dispatch(state.tr.insertText(text).setMeta("composition", 1));
      });
    };
    composed("/");
    composed("か");
    expect(menu()).toBeNull();
    // A menu that is open follows the composed letters, and leaves Enter to the input method.
    typeText(page, " /");
    composed("h");
    expect(labels()[0]).toBe("Heading 1");
    const tab = new KeyboardEvent("keydown", { key: "Tab", bubbles: true, isComposing: true });
    act(() => {
      page.editor.view.dom.dispatchEvent(tab);
    });
    expect(menu()).not.toBeNull();
    expect(shown(page).some((line) => line.startsWith("heading"))).toBe(false);
  });

  it("takes one undo to take back, which gives the typed words again", () => {
    const page = ask("quote", ["text "], [0, 5]);
    expect(shown(page)).toEqual(["text ", "quote:"]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["text /quote"]);
  });

  it("offers only a link to a page in a table cell, which has no room for blocks", () => {
    const page = ask("table", ["a "], [0, 2]);
    typeText(page, "/");
    expect(labels()).toEqual(["Link to page"]);
  });

  it("is clicked with the mouse without taking the caret out of the text", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, "/");
    const option = options().find((line) => line.textContent.startsWith("Quote"));
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    option?.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    act(() => option?.click());
    expect(shown(page)).toEqual(["quote:"]);
  });
});

describe("somebody types in a block while another makes it something else", () => {
  it("keeps the words and the new kind", () => {
    const { a, b, sync } = openPair(["", "last"]);
    caretAt(a, [0, 0]);
    typeText(a, "/todo");
    sync();
    // B sees "/todo" as text and types behind it while A takes the entry.
    caretAt(b, [0, 5], [0, 5], { focus: false });
    typeText(b, " milk");
    press(a, "Enter");
    sync();
    for (const page of [a, b] satisfies OpenPage[]) {
      expect(shown(page)).toEqual(["todo: milk", "last"]);
      expect(idOf(page.editor.state.doc.child(0))).toBe("b0");
    }
  });
});
