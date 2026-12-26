import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import {
  caret,
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import { hover } from "./testing";

closePagesAfterEach();

/** Presses the "+" beside the block at `index`. */
async function add(page: OpenPage, index: number): Promise<void> {
  await hover(page, index);
  await userEvent.click(screen.getByRole("button", { name: "Add a block below" }));
}

const menu = () => screen.queryByRole("listbox", { name: "Blocks" });

/** Lets what waited for the menu to close look at what is left. */
const settle = () =>
  act(async () => {
    await Promise.resolve();
  });

const undo = ({ editor }: OpenPage): void => {
  act(() => {
    editor.commands.undo();
  });
};

describe("the sign that the plus types to open the menu of blocks", () => {
  it("goes when the menu is closed with Escape, and one undo takes the line away", async () => {
    const page = openPage(["a", ">child", "b"]);
    await add(page, 0);
    expect(shown(page)).toEqual(["a", ">child", "/", "b"]);
    expect(press(page, "Escape")).toBe(true);
    await settle();
    expect(menu()).toBeNull();
    expect(shown(page)).toEqual(["a", ">child", "", "b"]);
    expect(caret(page)).toEqual([2, 0]);
    undo(page);
    expect(shown(page)).toEqual(["a", ">child", "b"]);
    act(() => {
      page.editor.commands.redo();
    });
    expect(shown(page)).toEqual(["a", ">child", "", "b"]);
  });

  it("leaves a line that is written in like any other", async () => {
    const page = openPage(["a", "b"]);
    await add(page, 0);
    press(page, "Escape");
    await settle();
    typeText(page, "on");
    expect(shown(page)).toEqual(["a", "on", "b"]);
    undo(page);
    expect(shown(page)).toEqual(["a", "", "b"]);
    undo(page);
    expect(shown(page)).toEqual(["a", "b"]);
  });

  it("goes when the caret is put elsewhere", async () => {
    const page = openPage(["a", "b"]);
    await add(page, 0);
    caretAt(page, [2, 1]);
    await settle();
    expect(shown(page)).toEqual(["a", "", "b"]);
    expect(caret(page)).toEqual([2, 1]);
  });

  it("goes from a line that was empty before, and undo brings no sign back", async () => {
    const page = openPage(["a", ""]);
    caretAt(page, [0, 1]);
    typeText(page, "!");
    await add(page, 1);
    expect(shown(page)).toEqual(["a!", "/"]);
    press(page, "Escape");
    await settle();
    expect(shown(page)).toEqual(["a!", ""]);
    undo(page);
    expect(shown(page)).toEqual(["a", ""]);
  });

  it("stays with what the person typed behind it", async () => {
    const page = openPage(["a"]);
    await add(page, 0);
    typeText(page, "x");
    press(page, "Escape");
    await settle();
    expect(shown(page)).toEqual(["a", "/x"]);
  });

  it("is taken by the choice, which leaves nothing else to take", async () => {
    const page = openPage(["a", "b"]);
    await add(page, 0);
    typeText(page, "quote");
    press(page, "Enter");
    await settle();
    expect(shown(page)).toEqual(["a", "quote:", "b"]);
    typeText(page, "/");
    press(page, "Escape");
    await settle();
    // A sign that the person typed is theirs.
    expect(shown(page)).toEqual(["a", "quote:/", "b"]);
  });

  it("goes from its own line when somebody else put a line above meanwhile", async () => {
    const { a, b, sync } = openPair(["alpha", "bravo"]);
    await add(a, 0);
    sync();
    expect(shown(b)).toEqual(["alpha", "/", "bravo"]);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    press(b, "Enter");
    sync();
    expect(menu()).not.toBeNull();
    press(a, "Escape");
    await settle();
    sync();
    expect(shown(a)).toEqual(["", "alpha", "", "bravo"]);
    expect(shown(b)).toEqual(shown(a));
  });
});
