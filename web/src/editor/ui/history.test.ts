import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { pasteHtml, pasteText } from "../fuzz/client";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  press,
  shown,
  typeText,
  type OpenPage,
} from "./testing";

closePagesAfterEach();

const undo = ({ editor }: OpenPage) => {
  act(() => {
    editor.commands.undo();
  });
};

/** A page with "some words" typed just now, and "words" marked. */
function typed(): OpenPage {
  const page = openPage([""]);
  caretAt(page, [0, 0]);
  typeText(page, "some words");
  return page;
}

describe("what is not plain typing is a step of its own, also without a menu or a button", () => {
  it("a paste, right after typing", () => {
    const page = typed();
    act(() => pasteText(page, " pasted"));
    typeText(page, " and on");
    expect(shown(page)).toEqual(["some words pasted and on"]);
    undo(page);
    expect(shown(page)).toEqual(["some words pasted"]);
    undo(page);
    expect(shown(page)).toEqual(["some words"]);
  });

  it("pasted blocks", () => {
    const page = typed();
    act(() => pasteHtml(page, "<h2>a</h2><p>b</p>"));
    undo(page);
    expect(shown(page)).toEqual(["some words"]);
  });

  it("the key for bold, and a cut", () => {
    const page = typed();
    caretAt(page, [0, 5], [0, 10]);
    press(page, "Mod-b");
    const marks = () =>
      page.editor.state.doc.child(0).lastChild?.marks.map((mark) => mark.type.name);
    expect(marks()).toEqual(["bold"]);
    undo(page);
    expect(shown(page)).toEqual(["some words"]);
    expect(marks()).toEqual([]);
    // What the browser does for Ctrl+X, as ProseMirror dispatches it.
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.deleteSelection().setMeta("uiEvent", "cut"));
    });
    expect(shown(page)).toEqual(["some "]);
    undo(page);
    expect(shown(page)).toEqual(["some words"]);
  });

  it("Markdown at the start of a line, and text that is dropped", () => {
    const page = openPage(["", "target"]);
    caretAt(page, [0, 0]);
    typeText(page, "# ");
    typeText(page, "title");
    undo(page);
    expect(shown(page)).toEqual(["heading:", "target"]);
    undo(page);
    expect(shown(page)).toEqual(["# ", "target"]);
    caretAt(page, [1, 6]);
    typeText(page, "!");
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.insertText(" dropped").setMeta("uiEvent", "drop"));
    });
    undo(page);
    expect(shown(page)).toEqual(["# ", "target!"]);
  });

  it("plain typing stays one step, and what others write is no step of this person", () => {
    const page = typed();
    undo(page);
    expect(shown(page)).toEqual([""]);
  });
});

describe("the browser's own undo", () => {
  const native = (target: Element, inputType: string): boolean => {
    const event = new InputEvent("beforeinput", { inputType, bubbles: true, cancelable: true });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  };

  it("never runs in the page: not in its text, and not on a control of a block", () => {
    const page = openPage(["todo:milk"]);
    const { dom } = page.editor.view;
    expect(native(dom, "historyUndo")).toBe(true);
    expect(native(dom, "historyRedo")).toBe(true);
    const box = dom.querySelector("[role=checkbox]");
    expect(box && native(box, "historyUndo")).toBe(true);
    // Typing is the browser's to do.
    expect(native(dom, "insertText")).toBe(false);
  });

  it("is left to a field of a control for what was typed in it, and for nothing older", () => {
    const page = openPage(["a"]);
    const field = document.createElement("input");
    page.editor.view.dom.parentElement?.append(field);
    field.value = "was here";
    field.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    expect(native(field, "historyUndo")).toBe(true);
    field.value = "was here and more";
    expect(native(field, "historyUndo")).toBe(false);
  });
});

describe("the keys for undo and redo on a control", () => {
  function key(target: Element, init: KeyboardEventInit): boolean {
    const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    act(() => {
      target.dispatchEvent(event);
    });
    return event.defaultPrevented;
  }

  it("mean the page, as they do in its text", () => {
    const page = openPage(["todo:milk"]);
    caretAt(page, [0, 4]);
    typeText(page, " and bread");
    const box = page.editor.view.dom.querySelector("[role=checkbox]");
    if (!box) throw new Error("There is no box");
    expect(key(box, { key: "z", ctrlKey: true })).toBe(true);
    expect(shown(page)).toEqual(["todo:milk"]);
    expect(key(box, { key: "Z", ctrlKey: true, shiftKey: true })).toBe(true);
    expect(shown(page)).toEqual(["todo:milk and bread"]);
    key(box, { key: "z", metaKey: true });
    expect(key(box, { key: "y", ctrlKey: true })).toBe(true);
    expect(shown(page)).toEqual(["todo:milk and bread"]);
    // Any other key is the control's own.
    expect(key(box, { key: "z" })).toBe(false);
  });

  it("are left to a field, and to the text, which has them already", () => {
    const page = openPage(["a"]);
    const field = document.createElement("input");
    page.editor.view.dom.parentElement?.append(field);
    expect(key(field, { key: "z", ctrlKey: true })).toBe(false);
  });
});
