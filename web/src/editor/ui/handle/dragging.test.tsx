import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { deleteBlocks } from "../../flat/moving";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  run,
  shown,
  type OpenPage,
} from "../testing";
import { edgeSpeed, scrollerOf } from "./scroll";
import {
  carrying,
  dragAbove,
  dropAbove,
  fire,
  frame,
  grab,
  handle,
  hoverRow,
  layOutForEach,
  line,
  zoneOf,
} from "./testing";

closePagesAfterEach();
layOutForEach();

const drawn = ({ editor }: OpenPage): number[] =>
  [...editor.view.dom.querySelectorAll(".blk")].flatMap((block, index) =>
    block.classList.contains("is-selected") ? [index] : [],
  );

/**
 * Drops something that is no block of the page, such as text from another window, and tells
 * whether the page kept it from the text.
 */
function swallowsDrops({ editor }: OpenPage): boolean {
  const block = editor.view.dom.firstElementChild;
  if (!block) throw new Error("The page is empty");
  Object.assign(document, { elementFromPoint: () => block });
  return fire(block, "drop", 5).defaultPrevented;
}

describe("a block dragged by its handle", () => {
  it("moves to where the line is, and is chosen there", async () => {
    const page = openPage(["a", "b", "c", "d"]);
    await grab(page, 1);
    expect(handle()?.classList.contains("opacity-0")).toBe(true);
    await dragAbove(page, 4);
    expect(line()).not.toBeNull();
    dropAbove(page, 4);
    expect(shown(page)).toEqual(["a", "c", "d", "b"]);
    expect(drawn(page)).toEqual([3]);
    expect(line()).toBeNull();
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["a", "b", "c", "d"]);
  });

  it("is the same block when somebody adds a line above during the drag", async () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie", "delta"]);
    await grab(a, 1);
    await dragAbove(a, 3);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    press(b, "Enter");
    sync();
    expect(shown(a)).toEqual(["", "alpha", "bravo", "charlie", "delta"]);
    await dragAbove(a, 5);
    dropAbove(a, 5);
    sync();
    expect(shown(a)).toEqual(["", "alpha", "charlie", "delta", "bravo"]);
    expect(shown(b)).toEqual(shown(a));
  });

  it("moves nothing when somebody deletes it during the drag", async () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie", "delta"]);
    await grab(a, 1);
    await dragAbove(a, 4);
    expect(line()).not.toBeNull();
    caretAt(b, [1, 0], [1, 0], { focus: false });
    run(b, deleteBlocks);
    sync();
    expect(line()).toBeNull();
    await dragAbove(a, 3);
    expect(line()).toBeNull();
    dropAbove(a, 3);
    sync();
    expect(shown(a)).toEqual(["alpha", "charlie", "delta"]);
    expect(shown(b)).toEqual(shown(a));
    expect(swallowsDrops(a)).toBe(false);
  });

  it("is chosen with its children after it was dragged down", async () => {
    const page = openPage(["parent", ">child", "x", "y", "z"]);
    await grab(page, 0);
    await dragAbove(page, 4);
    dropAbove(page, 4);
    expect(shown(page)).toEqual(["x", "y", "parent", ">child", "z"]);
    expect(drawn(page)).toEqual([2, 3]);
    press(page, "Delete");
    expect(shown(page)).toEqual(["x", "y", "z"]);
  });

  it("takes all chosen blocks along, in their order, as one step", async () => {
    const page = openPage(["alpha", "bravo", ">below", "charlie", "delta"]);
    caretAt(page, [0, 1]);
    press(page, "Escape");
    press(page, "Shift-ArrowDown");
    await grab(page, 0);
    // Among themselves they stay where they are.
    await dragAbove(page, 1);
    expect(line()).toBeNull();
    await dragAbove(page, 5);
    dropAbove(page, 5);
    expect(shown(page)).toEqual(["charlie", "delta", "alpha", "bravo", ">below"]);
    expect(drawn(page)).toEqual([2, 3, 4]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["alpha", "bravo", ">below", "charlie", "delta"]);
  });

  it("tells the browser what is dragged, and is never pasted by it", async () => {
    const page = openPage(["a", "b"]);
    await hoverRow(page, 1);
    const start = new MouseEvent("dragstart", { bubbles: true, cancelable: true });
    const carried = carrying();
    Object.defineProperty(start, "dataTransfer", { value: carried });
    act(() => {
      screen.getByRole("button", { name: "Block actions" }).dispatchEvent(start);
    });
    fire(window, "dragend");
    // A drop that the drag itself no longer follows still says what it carries.
    const drop = new MouseEvent("drop", { bubbles: true, cancelable: true });
    Object.defineProperty(drop, "dataTransfer", { value: carrying(carried.types) });
    act(() => {
      page.editor.view.dom.firstElementChild?.dispatchEvent(drop);
    });
    expect(drop.defaultPrevented).toBe(true);
    expect(shown(page)).toEqual(["a", "b"]);
  });

  it("takes nothing along once somebody has deleted the block that was grabbed", async () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie", "delta"]);
    caretAt(a, [0, 1]);
    press(a, "Escape");
    press(a, "Shift-ArrowDown");
    await grab(a, 0);
    await dragAbove(a, 4);
    expect(line()).not.toBeNull();
    expect(zoneOf(a).hidden).toBe(false);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    run(b, deleteBlocks);
    sync();
    // What the pointer held is gone, and the block that was chosen with it stays where it is.
    expect(zoneOf(a).hidden).toBe(true);
    await dragAbove(a, 3);
    dropAbove(a, 3);
    sync();
    expect(shown(a)).toEqual(["bravo", "charlie", "delta"]);
    expect(shown(b)).toEqual(shown(a));
  });

  it("takes only itself along when it is none of the chosen blocks", async () => {
    const page = openPage(["alpha", "bravo", "charlie", "delta"]);
    caretAt(page, [0, 1]);
    press(page, "Escape");
    press(page, "Shift-ArrowDown");
    await grab(page, 3);
    await dragAbove(page, 0);
    dropAbove(page, 0);
    expect(shown(page)).toEqual(["delta", "alpha", "bravo", "charlie"]);
    expect(drawn(page)).toEqual([0]);
  });
});

describe("a drag while the page scrolls", () => {
  it("keeps its handle and still drops the block", async () => {
    const page = openPage(["a", "b", "c", "d"]);
    await grab(page, 1);
    await dragAbove(page, 3);
    act(() => {
      document.dispatchEvent(new Event("scroll"));
    });
    expect(handle()).not.toBeNull();
    expect(line()).not.toBeNull();
    await dragAbove(page, 4);
    dropAbove(page, 4);
    expect(shown(page)).toEqual(["a", "c", "d", "b"]);
    expect(swallowsDrops(page)).toBe(false);
    await hoverRow(page, 0);
    expect(handle()?.classList.contains("opacity-0")).toBe(false);
  });

  it("is over when it is given up, so the handle shows again and later drops reach the text", async () => {
    const page = openPage(["a", "b", "c", "d"]);
    await grab(page, 1);
    act(() => {
      document.dispatchEvent(new Event("scroll"));
    });
    await dragAbove(page, 3);
    fire(window, "dragend");
    expect(shown(page)).toEqual(["a", "b", "c", "d"]);
    expect(line()).toBeNull();
    expect(swallowsDrops(page)).toBe(false);
    expect(handle()?.classList.contains("opacity-0")).toBe(false);
  });

  it("scrolls the page while the pointer is near its top or bottom edge", async () => {
    const page = openPage(Array.from({ length: 60 }, (_, index) => `Block ${index}`));
    const scroller = page.editor.view.dom.parentElement;
    if (!scroller) throw new Error("The editor stands in nothing");
    scroller.dataset["scrolls"] = "";
    scroller.style.overflowY = "auto";
    Object.defineProperties(scroller, {
      scrollHeight: { value: 1200 },
      clientHeight: { value: 400 },
      scrollTop: { value: 0, writable: true },
    });
    expect(scrollerOf(page.editor.view.dom)).toBe(scroller);
    await grab(page, 1);
    fire(zoneOf(page), "dragover", 200);
    await frame();
    await frame();
    expect(scroller.scrollTop).toBe(0);
    fire(zoneOf(page), "dragover", 396);
    await frame();
    await frame();
    expect(scroller.scrollTop).toBeGreaterThan(0);
    fire(zoneOf(page), "dragover", 3);
    // The pointer is known a frame after it has moved.
    await frame();
    const lowest = scroller.scrollTop;
    await frame();
    await frame();
    expect(scroller.scrollTop).toBeLessThan(lowest);
    fire(window, "dragend");
    const after = scroller.scrollTop;
    await frame();
    await frame();
    expect(scroller.scrollTop).toBe(after);
  });

  it("scrolls faster the nearer the pointer is to the edge, and not at all in the middle", () => {
    expect(edgeSpeed(200, 0, 400)).toBe(0);
    expect(edgeSpeed(380, 0, 400)).toBeGreaterThan(0);
    expect(edgeSpeed(399, 0, 400)).toBeGreaterThan(edgeSpeed(380, 0, 400));
    expect(edgeSpeed(500, 0, 400)).toBe(edgeSpeed(400, 0, 400));
    expect(edgeSpeed(10, 0, 400)).toBeLessThan(0);
    expect(edgeSpeed(10, 0, 0)).toBe(0);
  });
});
