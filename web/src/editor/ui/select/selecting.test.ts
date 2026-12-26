import { describe, expect, it } from "vitest";

import { flipToggle } from "../../flat/outlinePlugin";
import { BlockSelection } from "./blockSelection";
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

closePagesAfterEach();

/** The blocks that are chosen, as `[where it began, where it reaches]`, or null in the text. */
function chosen({ editor }: OpenPage): [number, number] | null {
  const { selection } = editor.state;
  return selection instanceof BlockSelection ? [selection.anchorIndex, selection.headIndex] : null;
}

const drawn = ({ editor }: OpenPage): number[] =>
  [...editor.view.dom.querySelectorAll(".blk")].flatMap((block, index) =>
    block.classList.contains("is-selected") ? [index] : [],
  );

function page(lines: readonly string[], at: [number, number] = [0, 0]) {
  const opened = openPage(lines);
  caretAt(opened, at);
  return opened;
}

describe("blocks chosen with the keyboard", () => {
  it("Escape chooses the block with the caret and its children, and Escape again gives the caret back", () => {
    const opened = page(["a", "toggle:b", ">c", "d"], [1, 1]);
    press(opened, "Escape");
    expect(chosen(opened)).toEqual([1, 1]);
    expect(drawn(opened)).toEqual([1, 2]);
    press(opened, "Escape");
    expect(chosen(opened)).toBeNull();
    expect(caret(opened)).toEqual([1, 1]);
  });

  it("the arrows go to the next block, and with Shift the choice reaches it", () => {
    const opened = page(["a", "b", "c", "d"], [1, 0]);
    press(opened, "Escape");
    press(opened, "ArrowDown");
    expect(chosen(opened)).toEqual([2, 2]);
    press(opened, "Shift-ArrowDown");
    expect(chosen(opened)).toEqual([2, 3]);
    expect(drawn(opened)).toEqual([2, 3]);
    press(opened, "Shift-ArrowUp");
    press(opened, "Shift-ArrowUp");
    expect(chosen(opened)).toEqual([2, 1]);
    expect(drawn(opened)).toEqual([1, 2]);
    // At the top there is nowhere to go, and the key does not fall through to the text.
    press(opened, "ArrowUp");
    expect(press(opened, "ArrowUp")).toBe(true);
    expect(chosen(opened)).toEqual([0, 0]);
  });

  it("steps over what a closed toggle hides", () => {
    const opened = page(["toggle:a", ">hidden", "b"]);
    run(opened, flipToggle(0));
    press(opened, "Escape");
    press(opened, "ArrowDown");
    expect(chosen(opened)).toEqual([2, 2]);
  });

  it("Delete removes the chosen blocks with their children", () => {
    const opened = page(["a", "b", ">c", "d"], [1, 0]);
    press(opened, "Escape");
    press(opened, "Delete");
    expect(shown(opened)).toEqual(["a", "d"]);
  });

  it("Mod-D puts a copy below and chooses it, with new ids", () => {
    const opened = page(["a", "b", ">c"], [1, 0]);
    press(opened, "Escape");
    press(opened, "Mod-d");
    expect(shown(opened)).toEqual(["a", "b", ">c", "b", ">c"]);
    expect(chosen(opened)).toEqual([3, 3]);
    const ids = opened.editor.state.doc.children.map((node): unknown => node.attrs["id"]);
    expect(new Set(ids).size).toBe(5);
  });

  it("Mod-Shift-arrows move what is chosen, and it stays chosen", () => {
    const opened = page(["a", "b", "c"], [1, 0]);
    press(opened, "Escape");
    press(opened, "Shift-ArrowDown");
    press(opened, "Mod-Shift-ArrowUp");
    expect(shown(opened)).toEqual(["b", "c", "a"]);
    expect(chosen(opened)).toEqual([0, 1]);
    press(opened, "Tab");
    expect(shown(opened)).toEqual(["b", "c", "a"]);
  });

  it("Tab moves the chosen blocks a level deeper", () => {
    const opened = page(["a", "b", "c"], [1, 0]);
    press(opened, "Escape");
    press(opened, "Shift-ArrowDown");
    press(opened, "Tab");
    expect(shown(opened)).toEqual(["a", ">b", ">c"]);
  });

  it("Enter goes back to the text, and a letter writes over nothing", () => {
    const opened = page(["one", "two"], [0, 1]);
    press(opened, "Escape");
    expect(press(opened, "x")).toBe(true);
    typeText(opened, "x");
    expect(shown(opened)).toEqual(["one", "two"]);
    press(opened, "Enter");
    expect(caret(opened)).toEqual([0, 3]);
    typeText(opened, "!");
    expect(shown(opened)).toEqual(["one!", "two"]);
  });

  it("Mod-A chooses every block once blocks are chosen", () => {
    const opened = page(["a", "b", "c"], [1, 0]);
    press(opened, "Escape");
    press(opened, "Mod-a");
    expect(drawn(opened)).toEqual([0, 1, 2]);
  });

  it("chooses the table when Escape is pressed in a cell", () => {
    const opened = page([""]);
    typeText(opened, "/table");
    press(opened, "Enter");
    press(opened, "Escape");
    expect(chosen(opened)).toEqual([0, 0]);
  });
});

describe("what others do while blocks are chosen", () => {
  it("leaves them chosen, also when a block is added above", () => {
    const { a, b, sync } = openPair(["a", "b", "c"]);
    caretAt(a, [1, 0]);
    press(a, "Escape");
    press(a, "Shift-ArrowDown");
    caretAt(b, [0, 0], [0, 0], { focus: false });
    press(b, "Enter");
    caretAt(b, [2, 1], [2, 1], { focus: false });
    typeText(b, "!");
    sync();
    expect(shown(a)).toEqual(["", "a", "b!", "c"]);
    expect(chosen(a)).toEqual([2, 3]);
    expect(drawn(a)).toEqual([2, 3]);
  });

  it("deletes only what was chosen, and what somebody typed there meanwhile is kept", () => {
    const { a, b, sync } = openPair(["a", "b", "c"]);
    caretAt(a, [1, 0]);
    press(a, "Escape");
    caretAt(b, [1, 1], [1, 1], { focus: false });
    typeText(b, " more");
    press(a, "Delete");
    sync();
    expect(shown(a)).toEqual(shown(b));
    expect(shown(a).join(" ")).toContain("more");
  });
});
