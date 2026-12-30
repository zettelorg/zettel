import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { moveBlock } from "../../flat/moving";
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
import { grip, hover, item } from "./testing";

closePagesAfterEach();

/** Chooses from the menu of the block with the caret, opened by its key. */
async function fromMenu(page: OpenPage, ...names: string[]): Promise<void> {
  press(page, "Mod-/");
  for (const name of names) await userEvent.click(await item(name));
}

/** Chooses from the menu of the block at `index`, opened by its grip. */
async function fromGrip(page: OpenPage, index: number, ...names: string[]): Promise<void> {
  await hover(page, index);
  await userEvent.click(grip());
  for (const name of names) await userEvent.click(await item(name));
}

describe("the menu of the block that somebody is writing in", () => {
  it("turns the block into another kind, and the caret stays where it was", async () => {
    const page = openPage(["second line here", "b"]);
    caretAt(page, [0, 16]);
    await fromMenu(page, "Turn into", "Quote");
    expect(caret(page)).toEqual([0, 16]);
    typeText(page, " and more");
    expect(shown(page)).toEqual(["quote:second line here and more", "b"]);
  });

  it("leaves marked words marked", async () => {
    const page = openPage(["second line here"]);
    caretAt(page, [0, 7], [0, 11]);
    await fromMenu(page, "Turn into", "Heading 2");
    typeText(page, "row");
    expect(shown(page)).toEqual(["heading:second row here"]);
  });

  it("gives a callout its colour, and the caret stays where it was", async () => {
    const page = openPage(["callout:note"]);
    caretAt(page, [0, 2]);
    await fromGrip(page, 0, "Colour", "Green");
    expect(page.editor.state.doc.firstChild?.attrs["color"]).toBe("green");
    typeText(page, "X");
    expect(shown(page)).toEqual(["callout:noXte"]);
  });

  it("moves and copies the block with the caret in its words", async () => {
    const page = openPage(["a", "bravo", ">child"]);
    caretAt(page, [1, 5]);
    await fromMenu(page, "Move up");
    typeText(page, "!");
    expect(shown(page)).toEqual(["bravo!", ">child", "a"]);
    await fromMenu(page, "Duplicate");
    typeText(page, "?");
    expect(shown(page)).toEqual(["bravo!", ">child", "bravo!?", ">child", "a"]);
  });

  it("puts the caret into a block that it was not in", async () => {
    const page = openPage(["alpha", "bravo"]);
    caretAt(page, [0, 3]);
    await fromGrip(page, 1, "Turn into", "Quote");
    expect(caret(page)).toEqual([1, 0]);
  });

  it("keeps the caret in the words when somebody else moved the block meanwhile", async () => {
    const { a, b, sync } = openPair(["alpha", "bravo", "charlie"]);
    caretAt(a, [1, 5]);
    press(a, "Mod-/");
    await userEvent.click(await item("Turn into"));
    run(b, moveBlock(1, { before: 3, indent: 0 }));
    caretAt(b, [2, 0], [2, 0], { focus: false });
    typeText(b, "so ");
    sync();
    await userEvent.click(await item("Heading 2"));
    typeText(a, " and more");
    sync();
    expect(shown(a)).toEqual(["alpha", "charlie", "heading:so bravo and more"]);
    expect(shown(b)).toEqual(shown(a));
  });
});

describe("what code and pictures have in the menu", () => {
  const attr = ({ editor }: OpenPage, index: number, name: string): unknown =>
    editor.state.doc.child(index).attrs[name];
  const wrap = () => screen.findByRole("menuitemcheckbox", { name: "Wrap lines" });

  it("breaks the long lines of code, and lets them scroll again", async () => {
    const page = openPage(["codeBlock:let a"]);
    caretAt(page, [0, 5]);
    press(page, "Mod-/");
    await userEvent.click(await wrap());
    expect(attr(page, 0, "longLines")).toBe("wrap");
    typeText(page, "b");
    expect(shown(page)).toEqual(["codeBlock:let ab"]);
    press(page, "Mod-/");
    expect(await wrap()).toBeChecked();
    await userEvent.click(await wrap());
    expect(attr(page, 0, "longLines")).toBeNull();
  });

  it("puts a picture on its side", async () => {
    const page = openPage(["a", "image:"]);
    await fromGrip(page, 1, "Align", "Right");
    expect(attr(page, 1, "align")).toBe("end");
    await fromGrip(page, 1, "Align", "Left");
    expect(attr(page, 1, "align")).toBeNull();
  });

  it("offers neither for a line of text", async () => {
    const page = openPage(["a"]);
    caretAt(page, [0, 1]);
    press(page, "Mod-/");
    await item("Duplicate");
    expect(screen.queryByRole("menuitemcheckbox")).toBeNull();
    expect(screen.queryByRole("menuitem", { name: "Align" })).toBeNull();
  });
});

describe("Delete in the menu of a block", () => {
  const lines = ["one", "two", "image:", "last"];

  it("leaves the caret in the text above, and the picture that moves up is not typed over", async () => {
    const page = openPage(lines);
    await fromGrip(page, 1, "Delete");
    expect(shown(page)).toEqual(["one", "image:", "last"]);
    expect(caret(page)).toEqual([0, 3]);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["oneZ", "image:", "last"]);
    act(() => {
      page.editor.commands.undo();
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(lines);
  });

  it("leaves the caret in the text above a picture, when the block below the picture goes", async () => {
    const page = openPage(lines);
    await fromGrip(page, 3, "Delete");
    expect(caret(page)).toEqual([1, 3]);
    typeText(page, "Z");
    expect(shown(page)).toEqual(["one", "twoZ", "image:"]);
  });

  it("takes the block with the caret, and those below it", async () => {
    const page = openPage(["one", "two", ">child", "last"]);
    caretAt(page, [1, 1]);
    await fromMenu(page, "Delete");
    expect(shown(page)).toEqual(["one", "last"]);
    expect(caret(page)).toEqual([0, 3]);
  });

  it("leaves the caret in text when somebody else put a picture above meanwhile", async () => {
    const { a, b, sync } = openPair(lines);
    caretAt(a, [1, 1]);
    press(a, "Mod-/");
    expect(await item("Delete")).toBeInTheDocument();
    run(b, moveBlock(2, { before: 1, indent: 0 }));
    sync();
    expect(shown(a)).toEqual(["one", "image:", "two", "last"]);
    await userEvent.click(await item("Delete"));
    typeText(a, "Z");
    sync();
    expect(shown(a)).toEqual(["oneZ", "image:", "last"]);
    expect(shown(b)).toEqual(shown(a));
  });
});
