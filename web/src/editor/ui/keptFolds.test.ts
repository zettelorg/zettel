import { Editor } from "@tiptap/core";
import * as Y from "yjs";
import { act } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";

import { openBody, pageBodyOptions } from "../collab/body";
import { readBlocks } from "../flat/model";
import { splitBlock } from "../flat/text";
import { closedToggles, flipToggle, Outline } from "../flat/outlinePlugin";
import { madeId } from "../schema/ids";
import { pageFolds } from "./pageFolds";
import { pageFrom } from "./testing";

const page = testId("PageId", 1);
const open: Editor[] = [];
afterEach(() => open.splice(0).forEach((editor) => editor.destroy()));

/** The page as somebody finds it who opens it, in the browser that keeps what they have folded. */
function opened(...lines: string[]): Editor {
  const doc = new Y.Doc();
  Y.applyUpdate(doc, pageFrom(lines));
  const extensions = openBody(doc, () => madeId("new")).extensions.map((one) =>
    one.name === Outline.name ? Outline.configure({ folds: pageFolds(page) }) : one,
  );
  const editor = new Editor({ ...pageBodyOptions, element: document.body, extensions });
  open.push(editor);
  return editor;
}

const flip = ({ state, view }: Editor, index: number) =>
  act(() => void flipToggle(index)(state, (tr) => view.dispatch(tr)));
const closed = ({ state }: Editor) => [...closedToggles(state)];

const LINES = ["toggle:one", ">inside", "heading:two", "below", "toggle:three", ">deeper"];

it("finds toggles and headings as this person left them", () => {
  const before = opened(...LINES);
  expect(closed(before)).toEqual([]);
  flip(before, 0);
  flip(before, 2);
  flip(before, 4);
  flip(before, 4);
  expect(closed(opened(...LINES))).toEqual(["b0", "b2"]);
});

it("keeps nothing of a block that folds nothing any more", () => {
  const before = opened(...LINES);
  flip(before, 0);
  act(() => before.view.dispatch(before.state.tr.setNodeAttribute(0, "kind", "quote")));
  flip(before, 4);
  expect(pageFolds(page).read()).toEqual(["b4"]);
});

it("keeps what two tabs have folded, each something else, and what one of them opens is open", () => {
  const [one, other] = [opened(...LINES), opened(...LINES)];
  flip(one, 0);
  flip(other, 2);
  expect(closed(opened(...LINES))).toEqual(["b0", "b2"]);
  // Nobody folds anything with a new line, in the tab that knows nothing of the other's fold.
  const before = vi.spyOn(Storage.prototype, "setItem");
  act(() => {
    one.commands.setTextSelection(readBlocks(one.state.doc)[3]?.end ?? 0);
    splitBlock(one.state, (tr) => one.view.dispatch(tr));
  });
  expect(before).not.toHaveBeenCalled();
  flip(other, 2);
  expect(closed(opened(...LINES))).toEqual(["b0"]);
});

it("leaves what another tab has folded in a block that has not come here yet", () => {
  const behind = opened(...LINES);
  flip(opened(...LINES, "toggle:new", ">more"), 6);
  flip(behind, 0);
  expect(pageFolds(page).read()).toEqual(["b6", "b0"]);
});
