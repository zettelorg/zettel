import { describe, expect, it } from "vitest";

import {
  caretAt,
  closePagesAfterEach,
  openPage,
  press,
  shown,
  typeText,
  type OpenPage,
} from "../testing";

closePagesAfterEach();

/** A table below a line, where Tab could move it a level deeper, with the caret in its first cell. */
function tableBelowLine(): OpenPage {
  const page = openPage(["above", ""]);
  caretAt(page, [1, 0]);
  typeText(page, "/table");
  press(page, "Enter");
  return page;
}

const firstRow = ({ editor }: OpenPage): string[] =>
  editor.state.doc
    .child(1)
    .child(0)
    .children.map((cell) => cell.textContent);

describe("the keys that arrange blocks", () => {
  it("leave Tab to a table while the caret is in it: the next cell, and the table stays where it is", () => {
    const page = tableBelowLine();
    typeText(page, "a");
    expect(press(page, "Tab")).toBe(true);
    typeText(page, "b");
    expect(firstRow(page)).toEqual(["a", "b", ""]);
    expect(shown(page)).toEqual(["above", "table:ab", ""]);
  });

  it("leave Shift and Tab to a table as well: the cell before, at the depth the table has", () => {
    const page = tableBelowLine();
    // The table as a whole is a block like any other.
    press(page, "Escape");
    press(page, "Tab");
    expect(shown(page)).toEqual(["above", ">table:", ""]);
    press(page, "Enter");
    typeText(page, "z");
    press(page, "Shift-Tab");
    typeText(page, "y");
    expect(shown(page)).toEqual(["above", ">table:yz", ""]);
  });

  it("are each a step of their own, however fast they follow what was typed", () => {
    const page = openPage(["above", "line"]);
    caretAt(page, [1, 4]);
    typeText(page, "!");
    press(page, "Tab");
    expect(shown(page)).toEqual(["above", ">line!"]);
    page.editor.commands.undo();
    expect(shown(page)).toEqual(["above", "line!"]);
  });
});
