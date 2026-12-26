import { describe, expect, it } from "vitest";

import { type Client, type ClientOptions, run, select, type } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks, outline, Pair } from "../fuzz/pair";
import { block, type SeedBlock } from "../fuzz/seed";

closeClientsAfterEach();

const table: SeedBlock = { ...block("t", "abcd"), table: true };

/** Cells per row of the first table. */
const shape = ({ editor }: Client) =>
  editor.state.doc.firstChild?.children.map((row) => row.childCount);

/** One adds a row while the other adds a column: the new row is one cell short. */
function addRowAndColumn(without: ClientOptions["without"] = []): Pair {
  const pair = new Pair([table], { without });
  select(pair.a, 0, 0);
  pair.a.editor.commands.addRowAfter();
  select(pair.b, 0, 0);
  pair.b.editor.commands.addColumnAfter();
  pair.merged();
  return pair;
}

describe("a row and a column added at the same time", () => {
  /** Both edit, twice: the binding writes what a plugin adds for a remote change with the next edit. */
  function editBoth(pair: Pair): number {
    type(pair.a, 0, 0, "1");
    type(pair.b, 1, 0, "2");
    pair.sync();
    type(pair.a, 0, 0, "3");
    pair.merged();
    return shape(pair.a)?.reduce((sum, cells) => sum + cells, 0) ?? 0;
  }

  it("leave the table one cell short instead of growing", () => {
    expect(editBoth(addRowAndColumn())).toBe(8);
  });

  it("are padded by every client at once with the stock repair", () => {
    expect(editBoth(addRowAndColumn(["noAutomaticTableRepair"]))).toBeGreaterThan(9);
  });
});

describe("a command on a table with a missing cell", () => {
  it("pads the table first, in the same step", () => {
    const { a } = addRowAndColumn();
    expect(shape(a)).toEqual([3, 2, 3]);
    select(a, 0, 0);
    expect(a.editor.commands.addRowAfter()).toBe(true);
    expect(shape(a)).toEqual([3, 3, 3, 3]);
    a.editor.commands.undo();
    expect(shape(a)).toEqual([3, 2, 3]);
  });

  it("tears no text apart, wherever the padding is", () => {
    const pair = new Pair([table]);
    select(pair.a, 0, 0);
    pair.a.editor.commands.addRowAfter();
    select(pair.b, 0, 0);
    pair.b.editor.commands.addColumnAfter();
    pair.merged();
    for (const act of ["addColumnAfter", "addRowBefore", "toggleHeaderRow"] as const) {
      select(pair.a, 0, 1);
      expect(pair.a.editor.commands[act]()).toBe(true);
    }
    const texts = outline(pair.a)
      .split(" | ")
      .filter((line) => !line.endsWith(":"));
    expect(texts.map((line) => line.replace(/^\w+:/, ""))).toEqual(["a", "b", "c", "d"]);
  });

  it("leaves other tables as they are", () => {
    const pair = new Pair([table, { ...table, id: "u" }]);
    for (const [client, act] of [
      [pair.a, "addRowAfter"],
      [pair.b, "addColumnAfter"],
    ] as const) {
      select(client, 0, 0);
      client.editor.commands[act]();
    }
    pair.merged();
    select(pair.a, 9, 0);
    pair.a.editor.commands.addRowAfter();
    expect(shape(pair.a)).toEqual([3, 2, 3]);
  });

  it("changes nothing outside a table, and nothing when it is only asked for", () => {
    const { editor } = openBlocks([table, block("x", "text")]);
    const before = editor.getJSON();
    select({ editor }, 0, 0);
    expect(editor.can().addRowAfter()).toBe(true);
    select({ editor }, 4, 0);
    expect(editor.commands.addRowAfter()).toBe(false);
    expect(editor.getJSON()).toEqual(before);
  });
});

describe("Tab in a table", () => {
  const press = ({ editor }: Client, key: string) =>
    editor.view.someProp("handleKeyDown", (handle) =>
      handle(editor.view, new KeyboardEvent("keydown", { key })),
    );

  it("goes to the next cell instead of indenting the table, and adds a row at the end", () => {
    const client = openBlocks([block("x", "text"), table]);
    select(client, 3, 0);
    press(client, "Tab");
    client.editor.view.dispatch(client.editor.state.tr.insertText("!"));
    expect(outline(client)).toBe("text | tableCell:a | tableCell:b | tableCell:c | tableCell:!");
    press(client, "Tab");
    client.editor.view.dispatch(client.editor.state.tr.insertText("new"));
    expect(outline(client)).toContain("tableCell:! | tableCell:new | tableCell:");
    expect(client.editor.state.doc.lastChild?.attrs["indent"]).toBe(0);
  });
});

it("a table without rows is a page like any other", () => {
  const pair = new Pair([table, block("x", "text")]);
  for (const [client, line] of [
    [pair.a, 0],
    [pair.b, 2],
  ] as const) {
    select(client, line, 0);
    client.editor.commands.deleteRow();
  }
  expect(pair.merged()).toBe("text");
  expect(pair.a.contentErrors).toEqual([]);
  expect(run(pair.a, () => true)).toBe(true);
});
