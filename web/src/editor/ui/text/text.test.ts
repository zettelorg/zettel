import { act } from "@testing-library/react";
import { keymap } from "@tiptap/pm/keymap";
import type { Plugin } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { insertTable } from "../slash/insert";
import {
  caret,
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  run,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import { selectOwnText } from "./selectText";
import { typedLinks } from "./typedLinks";

closePagesAfterEach();

/** Gives a page the keys of this folder, if the editor does not bring them itself. */
function withKeys(page: OpenPage): OpenPage {
  const { editor } = page;
  const has = (name: string) => editor.extensionManager.extensions.some((one) => one.name === name);
  const first = (plugin: Plugin, plugins: Plugin[]) => [plugin, ...plugins];
  act(() => {
    if (!has("selectText")) editor.registerPlugin(keymap({ "Mod-a": selectOwnText }), first);
    if (!has("typedLinks")) editor.registerPlugin(typedLinks(editor), first);
  });
  return page;
}

const open = (lines: readonly string[]): OpenPage => withKeys(openPage(lines));

/** The marks on the text of a block, piece by piece: `["plain ", "link:marked"]`. */
const pieces = ({ editor }: OpenPage, block = 0): string[] =>
  editor.state.doc
    .child(block)
    .children.map((node) => [...node.marks.map((mark) => mark.type.name), node.text].join(":"));

const hrefs = ({ editor }: OpenPage, block = 0): unknown[] =>
  editor.state.doc
    .child(block)
    .children.flatMap((node) => node.marks.map((mark): unknown => mark.attrs["href"]));

function typed(text: string, lines: readonly string[] = [""], at: [number, number] = [0, 0]) {
  const page = open(lines);
  caretAt(page, at);
  typeText(page, text);
  return page;
}

const undo = (page: OpenPage) => {
  act(() => {
    page.editor.commands.undo();
  });
};

describe("an address that is typed", () => {
  it.each([
    ["https://example.org/a", "https://example.org/a"],
    ["www.example.org", "https://www.example.org"],
    ["example.org/docs", "https://example.org/docs"],
  ])("%s becomes a link with the space behind it", (address, href) => {
    const page = typed(`see ${address} `);
    expect(pieces(page)).toEqual(["see ", `link:${address}`, " "]);
    expect(hrefs(page)).toEqual([href]);
    expect(caret(page)).toEqual([0, address.length + 5]);
  });

  it("is taken back by one undo, which leaves the text and the space", () => {
    const page = typed("see www.example.org ");
    undo(page);
    expect(pieces(page)).toEqual(["see www.example.org "]);
    typeText(page, "now");
    expect(pieces(page)).toEqual(["see www.example.org now"]);
  });

  it("becomes a link with Enter, which makes its line as ever; one undo leaves the line", () => {
    const page = typed("see www.example.org", ["bulleted:", "after"]);
    press(page, "Enter");
    expect(shown(page)).toEqual(["bulleted:see www.example.org", "bulleted:", "after"]);
    expect(pieces(page)).toEqual(["see ", "link:www.example.org"]);
    expect(caret(page)).toEqual([1, 0]);
    undo(page);
    expect(shown(page)).toEqual(["bulleted:see www.example.org", "bulleted:", "after"]);
    expect(pieces(page)).toEqual(["see www.example.org"]);
  });

  it("becomes a link with Enter in the middle of a line", () => {
    const page = typed(" www.example.org/a", ["see and more"], [0, 3]);
    press(page, "Enter");
    expect(shown(page)).toEqual(["see www.example.org/a", " and more"]);
    expect(pieces(page)).toEqual(["see ", "link:www.example.org/a"]);
  });

  it("leaves out the brackets and the full stop of the sentence around it", () => {
    expect(pieces(typed("(see https://example.org/a). "))).toEqual([
      "(see ",
      "link:https://example.org/a",
      "). ",
    ]);
    expect(pieces(typed("at (https://example.org/Rome_(city)), "))).toEqual([
      "at (",
      "link:https://example.org/Rome_(city)",
      "), ",
    ]);
  });

  it.each(["notes.txt ", "v1.2 ", "and/or ", "e.g. ", "example.org "])(
    "is not what only looks like one: %s",
    (text) => {
      expect(pieces(typed(text))).toEqual([text]);
    },
  );

  it("stays text in code, in a code block and as words marked as code", () => {
    expect(shown(typed("www.example.org ", ["codeBlock:"]))).toEqual([
      "codeBlock:www.example.org ",
    ]);
    const page = open([""]);
    caretAt(page, [0, 0]);
    act(() => {
      page.editor.commands.setMark("code");
    });
    typeText(page, "www.example.org ");
    expect(pieces(page)).toEqual(["code:www.example.org "]);
  });

  it("is left as it is when it is a link already, wherever that leads", () => {
    const page = typed("www.example.org");
    caretAt(page, [0, 0], [0, 15]);
    act(() => {
      page.editor.commands.setMark("link", { href: "https://elsewhere.example/" });
    });
    caretAt(page, [0, 15]);
    typeText(page, " ");
    expect(pieces(page)).toEqual(["link:www.example.org", " "]);
    expect(hrefs(page)).toEqual(["https://elsewhere.example/"]);
  });

  it("stays text on a page that may only be read", () => {
    const page = open([""]);
    caretAt(page, [0, 0]);
    act(() => page.editor.setEditable(false));
    typeText(page, "www.example.org ");
    expect(pieces(page)).toEqual(["www.example.org "]);
  });

  it("still lets the space make a list of the line, and reaches the other person as a link", () => {
    const { a, b, sync } = openPair(["", "last"]);
    withKeys(a);
    withKeys(b);
    caretAt(a, [0, 0]);
    typeText(a, "- ");
    typeText(a, "www.example.org ");
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["bulleted:www.example.org ", "last"]);
      expect(pieces(page)).toEqual(["link:www.example.org", " "]);
    }
  });
});

describe("Ctrl and A", () => {
  const marked = ({ editor }: OpenPage): string => {
    const { from, to } = editor.state.selection;
    return editor.state.doc.textBetween(from, to, "|");
  };

  it("marks the text of the block first, and the whole page the second time", () => {
    const page = open(["hello", "world"]);
    caretAt(page, [1, 2]);
    expect(press(page, "Mod-a")).toBe(true);
    expect(marked(page)).toBe("world");
    typeText(page, "x");
    expect(shown(page)).toEqual(["hello", "x"]);
    press(page, "Mod-a");
    press(page, "Mod-a");
    expect(marked(page)).toBe("hello|x");
  });

  it("marks the page at once in a block without text, and with all of a block's text marked", () => {
    const page = open(["hello", ""]);
    caretAt(page, [1, 0]);
    press(page, "Mod-a");
    expect(marked(page)).toBe("hello|");
    caretAt(page, [0, 0], [0, 5]);
    press(page, "Mod-a");
    expect(marked(page)).toBe("hello|");
  });

  it("marks the text of a cell in a table, and the code of a code block", () => {
    const page = open(["a", "codeBlock:let x"]);
    caretAt(page, [0, 1]);
    run(page, insertTable);
    typeText(page, "cell");
    press(page, "Mod-a");
    expect(marked(page)).toBe("cell");
    caretAt(page, [3, 2]);
    press(page, "Mod-a");
    expect(marked(page)).toBe("let x");
  });
});
