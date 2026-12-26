import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { flipToggle } from "../../flat/outlinePlugin";
import { turnInto } from "../../flat/turnInto";
import {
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

const blocks = ({ editor }: OpenPage) => [...editor.view.dom.querySelectorAll<HTMLElement>(".blk")];
const blockAt = (page: OpenPage, index: number) => {
  const block = blocks(page)[index];
  if (!block) throw new Error(`There is no block ${index}`);
  return block;
};

describe("the element of a block", () => {
  it("stays when the block becomes another kind, so a word that is being composed is not cut", () => {
    const page = openPage(["todo:milk", "bread"]);
    const before = blockAt(page, 0);
    const text = before.querySelector(".blk-text");
    run(page, turnInto({ kind: "heading", level: 2 }));
    expect(shown(page)).toEqual(["heading:milk", "bread"]);
    expect(blockAt(page, 0)).toBe(before);
    expect(before.querySelector(".blk-text")).toBe(text);
    expect(before.dataset["kind"]).toBe("heading");
    expect(before.getAttribute("aria-level")).toBe("2");
    expect(before.querySelector("[role=checkbox]")).toBeNull();
  });

  it("draws the indent it is stored with, and leaves a corrected one to the decoration", () => {
    const page = openPage(["a", ">>>b"]);
    const second = blockAt(page, 1);
    expect(second.style.getPropertyValue("--own-indent")).toBe("3");
    // Shown one level below the block above: the outline says so on the same element.
    expect(second.style.getPropertyValue("--indent").trim()).toBe("1");
  });

  it("says what an empty block is for", () => {
    const page = openPage(["", "heading:", "todo:x"]);
    caretAt(page, [0, 0]);
    expect(blockAt(page, 0).querySelector(".blk-text")?.getAttribute("data-placeholder")).toBe(
      "Type / for blocks",
    );
    expect(blockAt(page, 0).hasAttribute("data-empty")).toBe(true);
    expect(blockAt(page, 2).hasAttribute("data-empty")).toBe(false);
    expect(blockAt(page, 0).classList.contains("has-caret")).toBe(true);
    expect(blockAt(page, 1).classList.contains("has-caret")).toBe(false);
  });
});

describe("a to-do", () => {
  it("is ticked by its box, which writes one attribute and never the text", () => {
    const { a, b, sync } = openPair(["todo:milk"]);
    const box = blockAt(a, 0).querySelector<HTMLElement>("[role=checkbox]");
    expect(box?.getAttribute("aria-checked")).toBe("false");
    // The other person types in the same block at that moment.
    caretAt(b, [0, 4]);
    typeText(b, " and bread");
    act(() => box?.click());
    expect(box?.getAttribute("aria-checked")).toBe("true");
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["todo:milk and bread"]);
      expect(page.editor.state.doc.firstChild?.attrs["checked"]).toBe(true);
    }
    act(() => box?.click());
    expect(a.editor.state.doc.firstChild?.attrs["checked"]).toBeNull();
  });

  it("is ticked with Ctrl and Enter, as are all the to-dos that are marked", () => {
    const page = openPage(["todo:a", "todo:b", "c"]);
    const ticked = () =>
      page.editor.state.doc.children.map((node): unknown => node.attrs["checked"]);
    caretAt(page, [0, 1]);
    expect(press(page, "Mod-Enter")).toBe(true);
    expect(ticked()).toEqual([true, null, null]);
    caretAt(page, [0, 0], [2, 1]);
    press(page, "Mod-Enter");
    expect(ticked()).toEqual([true, true, null]);
    press(page, "Mod-Enter");
    expect(ticked()).toEqual([null, null, null]);
  });

  it("is ticked as a step of its own, and not at all on a page that may only be read", () => {
    const page = openPage(["todo:milk"]);
    caretAt(page, [0, 4]);
    typeText(page, " and bread");
    const box = blockAt(page, 0).querySelector<HTMLElement>("[role=checkbox]");
    act(() => box?.click());
    act(() => {
      page.editor.commands.undo();
    });
    // The tick goes, the words stay.
    expect(shown(page)).toEqual(["todo:milk and bread"]);
    expect(page.editor.state.doc.firstChild?.attrs["checked"]).toBeNull();
    act(() => page.editor.setEditable(false));
    act(() => box?.click());
    press(page, "Mod-Enter");
    expect(page.editor.state.doc.firstChild?.attrs["checked"]).toBeNull();
  });

  it("is indented by Tab as a step of its own", () => {
    const page = openPage(["a", "todo:b"]);
    caretAt(page, [1, 1]);
    typeText(page, "!");
    press(page, "Tab");
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["a", "todo:b!"]);
  });

  it("is no tab stop and keeps the caret where it is", () => {
    const page = openPage(["todo:milk"]);
    const box = blockAt(page, 0).querySelector<HTMLElement>("[role=checkbox]");
    expect(box?.tabIndex).toBe(-1);
    expect(box?.contentEditable).toBe("false");
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    box?.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
  });
});

describe("a toggle", () => {
  it("says whether it is open, and its arrow closes it for this person only", () => {
    const { a, b, sync } = openPair(["toggle:more", ">hidden"]);
    const twist = blockAt(a, 0).querySelector<HTMLElement>(".blk-twist");
    expect(twist?.getAttribute("aria-expanded")).toBe("true");
    act(() => twist?.click());
    expect(twist?.getAttribute("aria-expanded")).toBe("false");
    expect(blockAt(a, 1).hidden).toBe(true);
    sync();
    expect(blockAt(b, 1).hidden).toBe(false);
    run(a, flipToggle(0));
    expect(twist?.getAttribute("aria-expanded")).toBe("true");
  });
});
