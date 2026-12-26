import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { moveBlock } from "../../flat/moving";
import { pageOf, shownPage } from "../../fuzz/page";
import {
  caret,
  caretAt,
  closePagesAfterEach,
  openPage,
  press,
  shown,
  type OpenPage,
} from "../testing";
import { beforeAt, landing } from "./drop";

closePagesAfterEach();

describe("where a dragged block would land", () => {
  const rows = [{ top: 0, bottom: 20 }, null, { top: 30, bottom: 50 }];

  it("is above the first block whose middle is below the pointer, or at the end", () => {
    expect(beforeAt(rows, 5)).toBe(0);
    expect(beforeAt(rows, 15)).toBe(2);
    expect(beforeAt(rows, 39)).toBe(2);
    expect(beforeAt(rows, 41)).toBe(3);
    expect(beforeAt([], 0)).toBe(0);
  });

  it("is what the move really gives, however deep the pointer asks for", () => {
    const state = pageOf("a", ">b", "c", "d");
    // Below "a" and above its child: no deeper than one below "a", no shallower than the child.
    expect(landing(state, 3, 1, 0)).toEqual({ before: 1, indent: 1 });
    expect(landing(state, 3, 1, 9)).toEqual({ before: 1, indent: 1 });
    expect(landing(state, 0, 4, 9)).toEqual({ before: 4, indent: 1 });
    // Onto itself, or among its own children, is no move.
    expect(landing(state, 2, 2, 0)).toBeNull();
    expect(landing(state, 0, 1, 1)).toBeNull();
    let moved: string[] = [];
    moveBlock(3, { before: 1, indent: 9 })(state, (tr) => {
      moved = shownPage(state.apply(tr));
    });
    expect(moved).toEqual(["a", ">d", ">b", "c"]);
  });
});

/** Moves the pointer onto the block at `index`, as far as a page without a layout can say so. */
async function hover(page: OpenPage, index: number): Promise<void> {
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

const item = (name: string) => screen.findByRole("menuitem", { name: new RegExp(`^${name}`) });

describe("the handle beside a block", () => {
  it("stands at the block under the pointer, and goes when somebody writes", async () => {
    const page = openPage(["a", "b"]);
    expect(screen.queryByRole("button", { name: "Block actions" })).toBeNull();
    await hover(page, 1);
    expect(screen.getByRole("button", { name: "Block actions" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add a block below" })).toBeInTheDocument();
    caretAt(page, [0, 1]);
    act(() => {
      page.editor.commands.insertContent("!");
    });
    expect(screen.queryByRole("button", { name: "Block actions" })).toBeNull();
  });

  it("adds a line below the block and its children, with the menu of blocks open", async () => {
    const page = openPage(["a", ">child", "b"]);
    await hover(page, 0);
    await userEvent.click(screen.getByRole("button", { name: "Add a block below" }));
    expect(shown(page)).toEqual(["a", ">child", "/", "b"]);
    expect(caret(page)).toEqual([2, 1]);
    expect(screen.getByRole("listbox", { name: "Blocks" })).toBeInTheDocument();
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["a", ">child", "b"]);
  });

  it("uses an empty line as it is", async () => {
    const page = openPage(["a", ""]);
    await hover(page, 1);
    await userEvent.click(screen.getByRole("button", { name: "Add a block below" }));
    expect(shown(page)).toEqual(["a", "/"]);
  });

  it("opens a menu that duplicates, moves, turns and deletes the block with its children", async () => {
    const page = openPage(["a", "b", ">c"]);
    await hover(page, 1);
    const grip = () => screen.getByRole("button", { name: "Block actions" });
    await userEvent.click(grip());
    await userEvent.click(await item("Duplicate"));
    expect(shown(page)).toEqual(["a", "b", ">c", "b", ">c"]);
    expect(page.editor.view.hasFocus()).toBe(true);

    await hover(page, 1);
    await userEvent.click(grip());
    await userEvent.click(await item("Move up"));
    expect(shown(page)).toEqual(["b", ">c", "a", "b", ">c"]);

    await hover(page, 2);
    await userEvent.click(grip());
    await userEvent.click(await item("Turn into"));
    await userEvent.click(await item("Heading 2"));
    expect(shown(page)).toEqual(["b", ">c", "heading:a", "b", ">c"]);

    await hover(page, 0);
    await userEvent.click(grip());
    await userEvent.click(await item("Delete"));
    expect(shown(page)).toEqual(["heading:a", "b", ">c"]);
  });

  it("offers the colours of a callout, and sets one without touching its text", async () => {
    const page = openPage(["callout:note"]);
    await hover(page, 0);
    await userEvent.click(screen.getByRole("button", { name: "Block actions" }));
    await userEvent.click(await item("Colour"));
    await userEvent.click(await item("Rose"));
    expect(page.editor.state.doc.firstChild?.attrs["color"]).toBe("rose");
    expect(shown(page)).toEqual(["callout:note"]);
  });

  it("opens the same menu from the keyboard, and Escape gives the focus back to the text", async () => {
    const page = openPage(["a", "b"]);
    caretAt(page, [1, 1]);
    expect(press(page, "Mod-/")).toBe(true);
    expect(await item("Duplicate")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menuitem", { name: /Duplicate/ })).toBeNull();
    expect(page.editor.view.hasFocus()).toBe(true);
  });
});
