import { NodeSelection } from "@tiptap/pm/state";
import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { readBlocks } from "../../flat/model";
import { flipToggle } from "../../flat/outlinePlugin";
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
import { BlockSelection } from "./blockSelection";
import { deleteChosen } from "./deleting";

closePagesAfterEach();

function choose(page: OpenPage, index: number): void {
  caretAt(page, [index, 1]);
  press(page, "Escape");
}

function selectAlone({ editor }: OpenPage, index: number): void {
  const { state, view } = editor;
  const pos = readBlocks(state.doc)[index]?.pos ?? 0;
  act(() => {
    view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, pos)));
    view.focus();
  });
}

/** What a cut puts on the clipboard, by its kinds. */
function cut({ editor }: OpenPage): Map<string, string> {
  const copied = new Map<string, string>();
  const event = new Event("cut", { bubbles: true, cancelable: true });
  const clipboardData = {
    clearData: () => copied.clear(),
    setData: (kind: string, data: string) => void copied.set(kind, data),
  };
  Object.defineProperty(event, "clipboardData", { value: clipboardData });
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
  return copied;
}

const undo = ({ editor }: OpenPage): void => {
  act(() => {
    editor.commands.undo();
  });
};

describe.each(["Delete", "Backspace", "Mod-Backspace"])("%s on chosen blocks", (key) => {
  it("leaves the caret at the end of the text above, and the picture below is not typed over", () => {
    const page = openPage(["one", "two", "image:", "last"]);
    choose(page, 1);
    press(page, key);
    expect(shown(page)).toEqual(["one", "image:", "last"]);
    expect(caret(page)).toEqual([0, 3]);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["oneZ", "image:", "last"]);
  });
});

describe("where the caret is after chosen blocks are deleted", () => {
  it("is the end of the nearest text above, past blocks without text", () => {
    const page = openPage(["one", "divider:", "image:", "two", "last"]);
    choose(page, 3);
    press(page, "Delete");
    expect(caret(page)).toEqual([0, 3]);
  });

  it("is the start of the text below when there is none above", () => {
    const page = openPage(["two", "image:", "last"]);
    choose(page, 0);
    press(page, "Delete");
    expect(shown(page)).toEqual(["image:", "last"]);
    expect(caret(page)).toEqual([1, 0]);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["image:", "Zlast"]);
  });

  it("is nowhere on a page without text: a block is chosen, which no letter writes over", () => {
    const page = openPage(["two", "image:"]);
    choose(page, 0);
    press(page, "Delete");
    expect(page.editor.state.selection).toBeInstanceOf(BlockSelection);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["image:"]);
  });

  it("is in the first line of a page that was emptied", () => {
    const page = openPage(["only", ">child"]);
    choose(page, 0);
    press(page, "Delete");
    expect(shown(page)).toEqual([""]);
    expect(caret(page)).toEqual([0, 0]);
  });

  it("is not in what a closed toggle hides", () => {
    const page = openPage(["toggle:shut", ">hidden", "two", "last"]);
    run(page, flipToggle(0));
    choose(page, 2);
    press(page, "Delete");
    expect(caret(page)).toEqual([0, 4]);
    expect(page.editor.view.dom.children.item(1)?.hasAttribute("hidden")).toBe(true);
  });

  it("is in text after a picture that was selected by itself is deleted, and what is below it stays", () => {
    const page = openPage(["one", "image:", ">below", "image:", "last"]);
    selectAlone(page, 1);
    press(page, "Delete");
    expect(shown(page)).toEqual(["one", ">below", "image:", "last"]);
    expect(caret(page)).toEqual([0, 3]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["one", "image:", ">below", "image:", "last"]);
  });

  it("is where the other person's words end when they wrote above meanwhile", () => {
    const { a, b, sync } = openPair(["one", "two", "image:", "last"]);
    choose(a, 1);
    caretAt(b, [0, 3], [0, 3], { focus: false });
    typeText(b, " more");
    sync();
    press(a, "Delete");
    typeText(a, "Z");
    sync();
    expect(shown(a)).toEqual(["one moreZ", "image:", "last"]);
    expect(shown(b)).toEqual(shown(a));
  });
});

describe("a cut of whole blocks", () => {
  it("copies them, takes them away, and leaves the caret in text", () => {
    const page = openPage(["one", "two", ">child", "image:", "last"]);
    choose(page, 1);
    const copied = cut(page);
    expect(copied.get("text/plain")).toBe("two\n\nchild");
    expect(copied.get("text/html")).toContain("child");
    expect(shown(page)).toEqual(["one", "image:", "last"]);
    expect(caret(page)).toEqual([0, 3]);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["oneZ", "image:", "last"]);
  });

  it("is one step of undo, however fast it follows what was typed", () => {
    const page = openPage(["one", "two", "image:"]);
    caretAt(page, [0, 3]);
    typeText(page, " more");
    choose(page, 1);
    cut(page);
    expect(shown(page)).toEqual(["one more", "image:"]);
    undo(page);
    expect(shown(page)).toEqual(["one more", "two", "image:"]);
  });

  it("takes a picture that is selected by itself, and not the picture after it with the next letter", () => {
    const page = openPage(["one", "image:", "image:"]);
    selectAlone(page, 1);
    expect(cut(page).get("text/html")).toContain('data-type="image"');
    expect(shown(page)).toEqual(["one", "image:"]);
    expect(caret(page)).toEqual([0, 3]);
  });

  it("is the browser's own while text is marked, and nothing on a page that may only be read", () => {
    const page = openPage(["one", "two"]);
    caretAt(page, [0, 0], [0, 3]);
    expect(cut(page).get("text/plain")).toBe("one");
    expect(shown(page)).toEqual(["", "two"]);
    choose(page, 1);
    act(() => {
      page.editor.setEditable(false);
    });
    expect(cut(page).size).toBe(0);
    expect(shown(page)).toEqual(["", "two"]);
  });

  it("reaches everybody as it is, while somebody else writes in a block that stays", () => {
    const { a, b, sync } = openPair(["one", "two", "image:"]);
    choose(a, 1);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    typeText(b, "!");
    cut(a);
    sync();
    expect(shown(a)).toEqual(["!one", "image:"]);
    expect(shown(b)).toEqual(shown(a));
    typeText(a, "Z");
    sync();
    expect(shown(b)).toEqual(["!oneZ", "image:"]);
  });
});

describe("the command by itself", () => {
  it("deletes the block with the caret and those below it, and says the same without doing it", () => {
    const page = openPage(["one", "two", ">child", "last"]);
    caretAt(page, [1, 2]);
    expect(deleteChosen(page.editor.state)).toBe(true);
    expect(shown(page)).toEqual(["one", "two", ">child", "last"]);
    expect(run(page, deleteChosen)).toBe(true);
    expect(shown(page)).toEqual(["one", "last"]);
    expect(caret(page)).toEqual([0, 3]);
  });
});
