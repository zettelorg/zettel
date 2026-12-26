import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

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

/** A page that is one table of three by three, with the caret in its first cell. */
function tablePage(): OpenPage {
  const page = openPage([""]);
  caretAt(page, [0, 0]);
  typeText(page, "/table");
  press(page, "Enter");
  return page;
}

const cells = ({ editor }: OpenPage): string[][] =>
  editor.state.doc
    .child(0)
    .children.map((row) =>
      row.children.map(
        (cell) => `${cell.type.name === "tableHeader" ? "#" : ""}${cell.textContent}`,
      ),
    );

const item = (name: string) => screen.findByRole("menuitem", { name: new RegExp(`^${name}`) });

async function fromMenu(page: OpenPage, name: string): Promise<void> {
  press(page, "Mod-/");
  await userEvent.click(await item("Table"));
  await userEvent.click(await item(name));
}

describe("a table", () => {
  it("is drawn as a block, in a box that scrolls sideways", () => {
    const page = tablePage();
    const block = page.editor.view.dom.firstElementChild;
    expect(block?.classList.contains("blk-table")).toBe(true);
    expect(block?.querySelector("table")).not.toBeNull();
  });

  it("goes from cell to cell with Tab, and gets a row when Tab is pressed in the last one", () => {
    const page = tablePage();
    typeText(page, "a");
    press(page, "Tab");
    typeText(page, "b");
    press(page, "Shift-Tab");
    typeText(page, "!");
    expect(cells(page)[0]).toEqual(["#!", "#b", "#"]);
    for (let step = 0; step < 9; step++) press(page, "Tab");
    typeText(page, "new");
    expect(cells(page)).toHaveLength(4);
    expect(cells(page)[3]).toEqual(["new", "", ""]);
  });

  it("gets and loses rows and columns from the menu, each undone by one undo", async () => {
    const page = tablePage();
    typeText(page, "a");
    await fromMenu(page, "Add row below");
    expect(cells(page).map((row) => row.length)).toEqual([3, 3, 3, 3]);
    await fromMenu(page, "Add column after");
    expect(cells(page)[0]).toEqual(["#a", "#", "#", "#"]);
    expect(page.editor.view.hasFocus()).toBe(true);
    await fromMenu(page, "Delete column");
    expect(cells(page)[0]).toEqual(["#", "#", "#"]);
    page.editor.commands.undo();
    expect(cells(page)[0]).toEqual(["#a", "#", "#", "#"]);
    await fromMenu(page, "Delete row");
    expect(cells(page)).toHaveLength(3);
  });

  it("says whether its first row is a header, and changes that", async () => {
    const page = tablePage();
    press(page, "Mod-/");
    await userEvent.click(await item("Table"));
    const header = await screen.findByRole("menuitemcheckbox", { name: "Header row" });
    expect(header).toHaveAttribute("aria-checked", "true");
    await userEvent.click(header);
    expect(cells(page)[0]).toEqual(["", "", ""]);
  });

  it("is deleted from the menu as a whole", async () => {
    const page = tablePage();
    await fromMenu(page, "Delete table");
    expect(page.editor.state.doc.children.map((node) => node.type.name)).toEqual(["textBlock"]);
  });

  it("is still drawn as a block after somebody else wrote in it", () => {
    const { a, b, sync } = openPair(["", "below"]);
    caretAt(a, [0, 0]);
    typeText(a, "/table");
    press(a, "Enter");
    sync();
    const drawn = () => a.editor.view.dom.firstElementChild;
    expect(drawn()?.classList.contains("blk-table")).toBe(true);
    // The other person's caret is in the first cell: in the table, its row, the cell.
    run(b, (state, dispatch) => {
      dispatch?.(state.tr.insertText("theirs", 3));
      return true;
    });
    sync();
    expect(cells(a)[0]).toEqual(["#theirs", "#", "#"]);
    expect(drawn()?.classList.contains("blk-table")).toBe(true);
    expect(drawn()?.getAttribute("data-block")).toBe("table");
  });

  it("is changed from a menu that stayed open while somebody put a line above it", async () => {
    const { a, b, sync } = openPair([""]);
    caretAt(a, [0, 0]);
    typeText(a, "/table");
    press(a, "Enter");
    sync();
    press(a, "Mod-/");
    await userEvent.click(await item("Table"));
    run(b, (state, dispatch) => {
      dispatch?.(
        state.tr.insert(0, state.schema.node("textBlock", null, state.schema.text("above"))),
      );
      return true;
    });
    sync();
    expect(a.editor.state.doc.child(1).type.name).toBe("table");
    await userEvent.click(await item("Add row below"));
    sync();
    expect(b.editor.state.doc.child(1).childCount).toBe(4);
    press(a, "Mod-/");
    await userEvent.click(await item("Table"));
    run(b, (state, dispatch) => {
      dispatch?.(
        state.tr.insert(0, state.schema.node("textBlock", null, state.schema.text("top"))),
      );
      return true;
    });
    sync();
    await userEvent.click(await item("Delete table"));
    sync();
    expect(shown(b)).toEqual(["top", "above", ""]);
  });
});
