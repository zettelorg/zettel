import { NodeSelection, Plugin } from "@tiptap/pm/state";
import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { deleteBlocks, moveDown, moveUp } from "../../flat/moving";
import { indent } from "../../flat/nesting";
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

  it("Enter on a chosen picture selects it as the arrow keys do, and the key goes on to the picture", () => {
    const opened = page(["one", "image:", "two"], [0, 3]);
    // Stands for whoever knows what Enter means on a picture, and takes the key as they do.
    const seen: string[] = [];
    const watch = new Plugin({
      props: {
        handleKeyDown: ({ state }, { key }) => {
          const isOnPicture = state.selection instanceof NodeSelection;
          if (isOnPicture) seen.push(key);
          return isOnPicture;
        },
      },
    });
    act(() => {
      opened.editor.registerPlugin(watch, (plugin, plugins) => [plugin, ...plugins]);
    });
    press(opened, "Escape");
    press(opened, "ArrowDown");
    expect(chosen(opened)).toEqual([1, 1]);
    expect(seen).toEqual([]);
    expect(press(opened, "Enter")).toBe(true);
    const { selection } = opened.editor.state;
    expect(selection).toBeInstanceOf(NodeSelection);
    expect(selection.$from.index(0)).toBe(1);
    expect(seen).toEqual(["Enter"]);
    expect(shown(opened)).toEqual(["one", "image:", "two"]);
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

/** What a keyboard sends that writes without keys: a word of an input method, or a dictated one. */
function send({ editor }: OpenPage, event: Event): void {
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
}

describe("text that is written while blocks are chosen", () => {
  function twoChosen(): OpenPage {
    const opened = page(["alpha", "bravo", "charlie"], [2, 0]);
    press(opened, "Escape");
    press(opened, "Shift-ArrowUp");
    expect(chosen(opened)).toEqual([2, 1]);
    return opened;
  }

  it("goes to the end of the block chosen last when an input method begins a word", () => {
    const opened = twoChosen();
    send(opened, new CompositionEvent("compositionstart", { bubbles: true }));
    expect(chosen(opened)).toBeNull();
    expect(caret(opened)).toEqual([1, 5]);
    // The input method writes its word over whatever is selected by now.
    act(() => {
      const { view } = opened.editor;
      const { from, to } = view.state.selection;
      view.dispatch(view.state.tr.insertText("日", from, to));
    });
    send(opened, new CompositionEvent("compositionend", { bubbles: true }));
    expect(shown(opened)).toEqual(["alpha", "bravo日", "charlie"]);
  });

  it("is stopped when it can be, and written at the caret when it is a word being composed", () => {
    const opened = twoChosen();
    const typed = { data: "x", bubbles: true, cancelable: true };
    const dictated = new InputEvent("beforeinput", { ...typed, inputType: "insertText" });
    send(opened, dictated);
    expect(dictated.defaultPrevented).toBe(true);
    expect(chosen(opened)).toEqual([2, 1]);
    const pasted = new InputEvent("beforeinput", { ...typed, inputType: "insertFromPaste" });
    send(opened, pasted);
    expect(pasted.defaultPrevented).toBe(false);
    const composed = { data: "に", bubbles: true, cancelable: false };
    send(
      opened,
      new InputEvent("beforeinput", { ...composed, inputType: "insertCompositionText" }),
    );
    expect(chosen(opened)).toBeNull();
    expect(caret(opened)).toEqual([1, 5]);
    expect(shown(opened)).toEqual(["alpha", "bravo", "charlie"]);
  });

  it("goes to the nearest text when the chosen block is a picture", () => {
    const opened = page(["one", "image:", "two"], [0, 0]);
    press(opened, "Escape");
    press(opened, "ArrowDown");
    send(opened, new CompositionEvent("compositionstart", { bubbles: true }));
    expect(caret(opened)).toEqual([0, 3]);
  });
});

describe("a long page", () => {
  it("chooses a block by touching the element of that block only", () => {
    const opened = page(
      Array.from({ length: 2000 }, (_, index) => `Block ${index}`),
      [1000, 3],
    );
    const { dom } = opened.editor.view;
    const touched = new Set<Node>();
    const observer = new MutationObserver(() => undefined);
    observer.observe(dom, { attributes: true, childList: true, subtree: true });
    const read = () => {
      for (const { target } of observer.takeRecords()) touched.add(target);
    };
    press(opened, "Escape");
    read();
    expect(chosen(opened)).toEqual([1000, 1000]);
    expect([...touched]).toEqual([dom.children.item(1000)]);
    touched.clear();
    press(opened, "Escape");
    read();
    observer.disconnect();
    expect(chosen(opened)).toBeNull();
    expect([...touched]).toEqual([dom.children.item(1000)]);
  });
});

describe("what others do while blocks are chosen", () => {
  it("keeps to the chosen block when somebody moves it up, and to no other", () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie"]);
    caretAt(a, [1, 1]);
    press(a, "Escape");
    caretAt(b, [1, 1], [1, 1], { focus: false });
    run(b, moveUp);
    sync();
    expect(shown(a)).toEqual(["bravo", "alpha", "charlie"]);
    expect(chosen(a)).toEqual([0, 0]);
    expect(drawn(a)).toEqual([0]);
    press(a, "Delete");
    sync();
    expect(shown(b)).toEqual(["alpha", "charlie"]);
  });

  it("keeps to the chosen block when somebody moves it down", () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie"]);
    caretAt(a, [1, 1]);
    press(a, "Escape");
    caretAt(b, [1, 1], [1, 1], { focus: false });
    run(b, moveDown);
    sync();
    expect(shown(a)).toEqual(["alpha", "charlie", "bravo"]);
    expect(chosen(a)).toEqual([2, 2]);
    expect(drawn(a)).toEqual([2]);
  });

  it("does not take in a block that somebody moves between the chosen ones", () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie"]);
    caretAt(a, [1, 0]);
    press(a, "Escape");
    press(a, "Shift-ArrowDown");
    caretAt(b, [0, 1], [0, 1], { focus: false });
    run(b, moveDown);
    sync();
    expect(shown(a)).toEqual(["bravo", "alpha", "charlie"]);
    expect(drawn(a)).toEqual([0]);
    press(a, "Delete");
    sync();
    expect(shown(b)).toEqual(["alpha", "charlie"]);
  });

  it("stays with the rest when somebody deletes one of them, and takes in what is put below one", () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie", "delta"]);
    caretAt(a, [1, 0]);
    press(a, "Escape");
    press(a, "Shift-ArrowDown");
    caretAt(b, [1, 0], [1, 0], { focus: false });
    run(b, deleteBlocks);
    sync();
    expect(shown(a)).toEqual(["alpha", "charlie", "delta"]);
    expect(drawn(a)).toEqual([1]);
    caretAt(b, [2, 0], [2, 0], { focus: false });
    run(b, indent);
    sync();
    expect(shown(a)).toEqual(["alpha", "charlie", ">delta"]);
    expect(drawn(a)).toEqual([1, 2]);
  });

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
