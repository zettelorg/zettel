import { NodeSelection, type Selection, TextSelection } from "@tiptap/pm/state";
import { ySyncPluginKey } from "@tiptap/y-tiptap";
import { act } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import { closePagesAfterEach, openPage } from "./testing";

closePagesAfterEach();
afterEach(() => vi.restoreAllMocks());

/** A page whose text has never had the focus, and how often its view was moved. */
function onlyRead() {
  const page = openPage(["One", "image:", "Two"]);
  const { view } = page.editor;
  const moved = vi.spyOn(Element.prototype, "scrollTop", "set");
  // A place that is above the window: whoever shows it has to move the view.
  vi.spyOn(view, "coordsAtPos").mockReturnValue({ top: -500, bottom: -480, left: 0, right: 0 });
  return { ...page, view, moved };
}

/** The browser gives the text the focus, and puts its caret at the start. */
const focusAtStart = (dom: HTMLElement) =>
  act(() => {
    dom.focus();
    const first = document.createTreeWalker(dom, NodeFilter.SHOW_TEXT).nextNode();
    document.getSelection()?.collapse(first, 0);
    document.dispatchEvent(new Event("selectionchange"));
  });

it("stays when the text gets the focus and the browser puts a caret at its start", () => {
  const { view, moved } = onlyRead();
  focusAtStart(view.dom);
  expect(view.hasFocus()).toBe(true);
  expect(moved).not.toHaveBeenCalled();
});

it("stays when the focus comes after a change that wanted to show its place and could not", () => {
  const { view, moved } = onlyRead();
  act(() => view.dispatch(view.state.tr.scrollIntoView()));
  moved.mockClear();
  return Promise.resolve().then(() => {
    focusAtStart(view.dom);
    expect(moved).not.toHaveBeenCalled();
  });
});

it("moves for a change that asks for it, and not for the next one", async () => {
  const { view, moved } = onlyRead();
  act(() => view.focus());
  const select = (selection: Selection) => view.state.tr.setSelection(selection);
  act(() => view.dispatch(select(TextSelection.atEnd(view.state.doc)).scrollIntoView()));
  expect(moved).toHaveBeenCalled();
  await Promise.resolve();
  moved.mockClear();
  act(() => view.dispatch(select(NodeSelection.create(view.state.doc, 5))));
  expect(moved).not.toHaveBeenCalled();
});

it("does not move for what somebody else writes, while the caret is in sight", () => {
  const { view, moved } = onlyRead();
  act(() => view.focus());
  const theirs = { isChangeOrigin: true, isUndoRedoOperation: false };
  act(() => view.dispatch(view.state.tr.setMeta(ySyncPluginKey, theirs).scrollIntoView()));
  expect(moved).not.toHaveBeenCalled();
  const undone = { ...theirs, isUndoRedoOperation: true };
  act(() => view.dispatch(view.state.tr.setMeta(ySyncPluginKey, undone).scrollIntoView()));
  expect(moved).toHaveBeenCalled();
});
