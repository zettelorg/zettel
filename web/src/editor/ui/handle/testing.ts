import { act, screen } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";

import { slowParts } from "../format/testing";
import type { OpenPage } from "../testing";
import * as handleParts from "./handleParts";
import type { HandleParts } from "./lazy";

/** The handle beside a block, fetched when the test says so. A page gets it as `loadHandle`. */
export const slowHandle = () => slowParts<HandleParts>(handleParts);

/** Moves the pointer onto the block at `index`, as far as a page without a layout can say so. */
export async function hover(page: OpenPage, index: number): Promise<void> {
  const block = page.editor.view.dom.children.item(index);
  Object.assign(document, { elementFromPoint: () => block });
  Object.assign(page.editor.view.dom, {
    getBoundingClientRect: () => ({ left: 100, right: 700, top: 0, bottom: 500 }),
  });
  await act(async () => {
    document.dispatchEvent(
      new MouseEvent("mousemove", { clientX: 120, clientY: 10, bubbles: true }),
    );
    await new Promise((resolve) => requestAnimationFrame(resolve));
  });
}

/** The entry of an open menu whose name begins like that. */
export const item = (name: string) =>
  screen.findByRole("menuitem", { name: new RegExp(`^${name}`) });

/** The grip of the handle, which opens the menu of its block. */
export const grip = () => screen.getByRole("button", { name: "Block actions" });

/** How tall a block is drawn in a page that is laid out, and where its text begins and ends. */
const ROW = 20;
export const LEFT = 100;
export const RIGHT = 700;
/** How wide a level of indent is drawn. */
export const LEVEL = 24;

const box = (top: number, height: number) => ({
  top,
  bottom: top + height,
  height,
  left: LEFT,
  right: RIGHT,
  width: RIGHT - LEFT,
  x: LEFT,
  y: top,
  toJSON: () => ({}),
});

/** Every block is a row below the one before, and what scrolls the page shows 400 pixels of it. */
function layOut(this: HTMLElement): DOMRect {
  const parent = this.parentElement;
  if (this.dataset["scrolls"] !== undefined) return box(0, 400);
  if (this.classList.contains("ProseMirror")) return box(0, this.children.length * ROW);
  if (!parent?.classList.contains("ProseMirror")) return box(0, 0);
  return box([...parent.children].indexOf(this) * ROW, ROW);
}

/** What a drag carries, as far as its kinds go. The blocks are known to the editor itself. */
export function carrying(types: string[] = []) {
  return {
    types,
    dropEffect: "none",
    setData: (type: string) => void types.push(type),
    getData: () => "",
    setDragImage: () => undefined,
  };
}

export function fire(target: EventTarget, type: string, clientY = 0, clientX = LEFT): Event {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, clientX, clientY });
  Object.defineProperty(event, "dataTransfer", { value: carrying() });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
}

export const frame = () =>
  act(async () => {
    await new Promise((resolve) => requestAnimationFrame(resolve));
  });

/**
 * Lays the pages out for each test of the file that calls it: jsdom gives everything the same place.
 * Blocks are rows of the same height, and the text is as wide as `LEFT` and `RIGHT` say.
 */
export function layOutForEach(): void {
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(layOut);
  });
  afterEach(() => {
    // A drag that a failed test left open would keep every later one from beginning.
    fire(window, "dragend");
    vi.restoreAllMocks();
  });
}

export const handle = () => document.querySelector("[data-block-handle]");
export const line = () => document.querySelector("[data-drop-line]");

/** Moves the pointer onto the block at `index` of a page that is laid out. */
export async function hoverRow(page: OpenPage, index: number): Promise<void> {
  const block = page.editor.view.dom.children.item(index);
  Object.assign(document, { elementFromPoint: () => block });
  act(() => {
    document.dispatchEvent(
      new MouseEvent("mousemove", { clientX: LEFT + 20, clientY: index * ROW + 10, bubbles: true }),
    );
  });
  await frame();
}

/** Takes the block at `index` by its grip. */
export async function grab(page: OpenPage, index: number): Promise<void> {
  await hoverRow(page, index);
  fire(screen.getByRole("button", { name: "Block actions" }), "dragstart", index * ROW + 10);
  await frame();
}

/** What takes the drop while blocks of the page are dragged. It lies over the whole window. */
export function zoneOf({ editor }: OpenPage): HTMLElement {
  const zone = editor.view.dom.parentElement?.querySelector<HTMLElement>("[data-drop-zone]");
  if (!zone) throw new Error("The page has nowhere to drop blocks");
  return zone;
}

/**
 * Drags to above the block at `before`: the pointer is in the upper half of its row, and at the
 * very start of the text unless `x` says where.
 */
export async function dragAbove(page: OpenPage, before: number, x = LEFT + 1): Promise<void> {
  fire(zoneOf(page), "dragover", before * ROW + 2, x);
  await frame();
}

export function dropAbove(page: OpenPage, before: number, x = LEFT + 1): void {
  fire(zoneOf(page), "drop", before * ROW + 2, x);
}
