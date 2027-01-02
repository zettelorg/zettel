import { NodeSelection } from "@tiptap/pm/state";
import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { readBlocks } from "../../flat/model";
import { pasteHtml, pasteText } from "../../fuzz/client";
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
import { BlockSelection, holdsBlocks } from "./blockSelection";

closePagesAfterEach();

/** Selects the block at `index` by itself, as the arrow keys and a click select a picture. */
function selectAlone({ editor }: OpenPage, index: number): void {
  const { state, view } = editor;
  const pos = readBlocks(state.doc)[index]?.pos ?? 0;
  act(() => {
    view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, pos)));
    view.focus();
  });
}

/** Chooses the block at `index`, with its children, as Escape does. */
function choose(page: OpenPage, index: number): void {
  caretAt(page, [index, 0]);
  press(page, "Escape");
}

const isHeld = ({ editor }: OpenPage): boolean => holdsBlocks(editor.state);

function send({ editor }: OpenPage, event: Event): void {
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
}

const WITHOUT_TEXT = ["image:", "file:", "divider:", "pageBlock:", "databaseBlock:"];

describe("a block that is selected by itself", () => {
  it.each(WITHOUT_TEXT)("is not written over by a letter: %s", (block) => {
    const page = openPage(["one", block, "last"]);
    selectAlone(page, 1);
    expect(isHeld(page)).toBe(true);
    expect(press(page, "Z")).toBe(true);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["one", block, "last"]);
    expect(isHeld(page)).toBe(true);
  });

  it("is not written over by text that arrives without a key", () => {
    const page = openPage(["one", "image:", "last"]);
    selectAlone(page, 1);
    const typed = { data: "x", bubbles: true, cancelable: true, inputType: "insertText" };
    const dictated = new InputEvent("beforeinput", typed);
    send(page, dictated);
    expect(dictated.defaultPrevented).toBe(true);
    // A word of an input method cannot be stopped, and is written in the nearest text.
    send(page, new CompositionEvent("compositionstart", { bubbles: true }));
    expect(caret(page)).toEqual([0, 3]);
    expect(shown(page)).toEqual(["one", "image:", "last"]);
  });

  it.each(["Shift-Enter", "Mod-Enter", "Alt-Enter", "Mod-Shift-Enter"])(
    "stays when %s is pressed",
    (key) => {
      const page = openPage(["one", "divider:", "last"]);
      selectAlone(page, 1);
      expect(press(page, key)).toBe(true);
      expect(shown(page)).toEqual(["one", "divider:", "last"]);
    },
  );

  it("gets pasted text in the text beside it, and stays", () => {
    const page = openPage(["one", "image:", "last"]);
    selectAlone(page, 1);
    act(() => {
      pasteText(page, "pasted");
    });
    expect(shown(page)).toEqual(["onepasted", "image:", "last"]);
    expect(caret(page)).toEqual([0, 9]);
  });

  it("refuses pasted text on a page without any text", () => {
    const page = openPage(["image:"]);
    selectAlone(page, 0);
    act(() => {
      pasteText(page, "pasted");
    });
    expect(shown(page)).toEqual(["image:"]);
  });
});

describe("the keys that delete chosen blocks", () => {
  it.each(["Backspace", "Delete"])("leave the undo history alone in text: %s", (key) => {
    const page = openPage(["one"]);
    caretAt(page, [0, 3]);
    typeText(page, " and");
    press(page, key);
    typeText(page, " more");
    act(() => {
      page.editor.commands.undo();
    });
    // The words before and after the key were typed in one go, and go in one.
    expect(shown(page)).toEqual(["one"]);
  });
});

describe("blocks that are chosen", () => {
  it.each(["Shift-Enter", "Mod-Enter", "Alt-Enter", "Mod-Shift-Enter"])(
    "stay, with their children, when %s is pressed",
    (key) => {
      const page = openPage(["one", "parent", ">child", "two"]);
      choose(page, 1);
      expect(press(page, key)).toBe(true);
      expect(shown(page)).toEqual(["one", "parent", ">child", "two"]);
      expect(page.editor.state.selection).toBeInstanceOf(BlockSelection);
    },
  );

  it("are still ticked by Ctrl and Enter when they are to-dos, and keep their text", () => {
    const page = openPage(["todo:milk", "todo:bread", "last"]);
    choose(page, 0);
    press(page, "Shift-ArrowDown");
    press(page, "Mod-Enter");
    const ticked = page.editor.state.doc.children.map((node): unknown => node.attrs["checked"]);
    expect(ticked).toEqual([true, true, null]);
    expect(shown(page)).toEqual(["todo:milk", "todo:bread", "last"]);
  });

  it("get pasted text at the end of the one chosen last, where Enter would put the caret", () => {
    const page = openPage(["alpha", "bravo", "charlie"]);
    choose(page, 1);
    act(() => {
      pasteText(page, "pasted");
    });
    expect(shown(page)).toEqual(["alpha", "bravopasted", "charlie"]);
    expect(caret(page)).toEqual([1, 11]);
  });

  it("are not written over when they are a table", () => {
    const page = openPage(["one", ""]);
    caretAt(page, [1, 0]);
    typeText(page, "/table");
    press(page, "Enter");
    press(page, "Escape");
    expect(isHeld(page)).toBe(true);
    press(page, "Z");
    typeText(page, "Z");
    press(page, "Shift-Enter");
    expect(shown(page)).toEqual(["one", "table:", ""]);
  });

  it("are replaced by blocks that are pasted over them", () => {
    const page = openPage(["alpha", "bravo", "charlie"]);
    choose(page, 0);
    const { view } = page.editor;
    const copied = view.serializeForClipboard(view.state.selection.content()).dom.innerHTML;
    choose(page, 1);
    act(() => {
      pasteHtml(page, copied);
    });
    expect(shown(page)).toEqual(["alpha", "alpha", "charlie"]);
  });

  it("stay for everybody while one person presses keys on them and another writes in them", () => {
    const { a, b, sync } = openPair(["one", "parent", ">child", "image:", "two"]);
    choose(a, 1);
    caretAt(b, [2, 5], [2, 5], { focus: false });
    typeText(b, "!");
    sync();
    press(a, "Shift-Enter");
    typeText(a, "Z");
    selectAlone(a, 3);
    press(a, "Shift-Enter");
    typeText(a, "Z");
    sync();
    expect(shown(a)).toEqual(["one", "parent", ">child!", "image:", "two"]);
    expect(shown(b)).toEqual(shown(a));
  });
});
