import type { Editor } from "@tiptap/core";

import type { DropPlace } from "./held";

/** How far beside the text the pointer still means the block on its line. */
const REACH = 72;

/**
 * Whether a pointer at `x` is at the text or in the margin beside it. The handle stands in that
 * margin, so the margin counts wherever the pointer is followed from the handle: for the block the
 * handle is shown at, and for the place where dragged blocks may be let go.
 */
export function isBeside(editor: Editor, x: number): boolean {
  const { left, right } = editor.view.dom.getBoundingClientRect();
  return x >= left - REACH && x <= right + REACH;
}

/** How wide one level of indent is drawn, in pixels. */
function indentStep(editor: Editor): number {
  const styles = getComputedStyle(editor.view.dom);
  const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  return (Number.parseFloat(styles.getPropertyValue("--indent-step")) || 1.5) * rem;
}

/**
 * Whether the block that a line above `before` stands at begins on the right, as a block in a script
 * that is written from right to left does. At the end of the page that is the last block.
 */
function beginsRight(editor: Editor, before: number): boolean {
  const { dom } = editor.view;
  const block = dom.children.item(before) ?? dom.lastElementChild;
  return block !== null && getComputedStyle(block).direction === "rtl";
}

/**
 * How deep a pointer at `x` asks for above the block at `before`: the levels between the pointer
 * and the edge of the page that the block begins at.
 */
export function depthAt(editor: Editor, before: number, x: number): number {
  const { left, right } = editor.view.dom.getBoundingClientRect();
  const inwards = beginsRight(editor, before) ? right - x : x - left;
  return Math.max(0, Math.floor(inwards / indentStep(editor)));
}

/** Where the line that shows a place is drawn. It begins at the dot, on the side given by `dir`. */
export interface Line {
  top: number;
  left: number;
  width: number;
  dir: "ltr" | "rtl";
}

/** Between two blocks, or at the one there is. */
function gapAt(editor: Editor, before: number): number {
  const blocks = editor.view.dom.children;
  const below = blocks.item(before)?.getBoundingClientRect();
  const above = blocks.item(before - 1)?.getBoundingClientRect();
  if (below && above) return (above.bottom + below.top) / 2;
  return below?.top ?? above?.bottom ?? 0;
}

/**
 * The line for a place: between the blocks, and moved in as far as the depth there, from the same
 * side that the depth was measured from.
 */
export function lineAt(editor: Editor, { before, indent }: DropPlace): Line {
  const page = editor.view.dom.getBoundingClientRect();
  const isRight = beginsRight(editor, before);
  const inset = indent * indentStep(editor);
  return {
    top: gapAt(editor, before) - 1,
    left: isRight ? page.left : page.left + inset,
    width: Math.max(page.right - page.left - inset, 0),
    dir: isRight ? "rtl" : "ltr",
  };
}
