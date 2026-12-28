import { EditorState, NodeSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import {
  after,
  caretOf,
  notedBlocks,
  notedPieces,
  pageAfter,
  pageOf,
  piecesOf,
  schema,
  selecting,
  shownPage,
} from "../fuzz/page";
import {
  type Destination,
  deleteBlocks,
  duplicateBlocks,
  moveBlock,
  moveDown,
  moveUp,
} from "./moving";

const page = pageOf("a", ">b", ">>c", ">d", "e", ">f");

describe("a block and its children move together", () => {
  it.each([
    ["up, over the sibling and its children", 4, moveUp, ["e", ">f", "a", ">b", ">>c", ">d"]],
    ["down", 0, moveDown, ["e", ">f", "a", ">b", ">>c", ">d"]],
    ["below one parent only", 1, moveDown, ["a", ">d", ">b", ">>c", "e", ">f"]],
    ["up below one parent only", 3, moveUp, ["a", ">d", ">b", ">>c", "e", ">f"]],
    ["not out of its parent", 1, moveUp, null],
    ["not past the last sibling", 3, moveDown, null],
  ])("%s", (_name, index, command, expected) => {
    expect(pageAfter(selecting(page, [index, 0]), command)).toEqual(expected);
  });

  it("several selected blocks, with the parent of those that lie deeper", () => {
    const selected = selecting(page, [3, 0], [4, 1]);
    expect(pageAfter(selected, moveUp)).toBeNull();
    const more = pageOf("a", "b", ">c", "d", "e");
    expect(pageAfter(selecting(more, [2, 0], [3, 1]), moveUp)).toEqual(["b", ">c", "d", "a", "e"]);
    expect(pageAfter(selecting(more, [2, 0], [3, 1]), moveDown)).toEqual([
      "a",
      "e",
      "b",
      ">c",
      "d",
    ]);
  });

  it("the caret stays in its text, and a selected divider stays selected", () => {
    const moved = after(selecting(page, [5, 1]), moveUp);
    expect(moved).toBeNull();
    const up = after(selecting(page, [4, 1]), moveUp);
    expect(up && caretOf(up)).toEqual(["b4", 1]);
    const divided = pageOf("a", "divider:", "b");
    const selection = NodeSelection.create(divided.doc, 3);
    const down = after(divided.apply(divided.tr.setSelection(selection)), moveDown);
    expect(down?.selection).toBeInstanceOf(NodeSelection);
    expect(down?.selection.from).toBe(6);
  });

  it("a gap that a merge left is closed as it was shown, so the shape does not change", () => {
    const gapped = pageOf("a", ">>>b", ">c", "d");
    expect(shownPage(gapped)).toEqual(["a", ">b", ">c", "d"]);
    expect(pageAfter(selecting(gapped, [2, 0]), moveUp)).toEqual(["a", ">c", ">b", "d"]);
  });
});

describe("dropping a block", () => {
  it.each<[string, number, Destination, string[] | null]>([
    ["at the end", 0, { before: 6, indent: 0 }, ["e", ">f", "a", ">b", ">>c", ">d"]],
    ["at the start", 4, { before: 0, indent: 3 }, ["e", ">f", "a", ">b", ">>c", ">d"]],
    ["as a child", 4, { before: 2, indent: 2 }, ["a", ">b", ">>e", ">>>f", ">>c", ">d"]],
    [
      "above a child, as a child of the same parent",
      4,
      { before: 1, indent: 0 },
      ["a", ">e", ">>f", ">b", ">>c", ">d"],
    ],
    [
      "where it is, one level less",
      2,
      { before: 3, indent: 1 },
      ["a", ">b", ">c", ">d", "e", ">f"],
    ],
    ["into itself", 0, { before: 2, indent: 0 }, null],
    ["where it is", 1, { before: 1, indent: 1 }, null],
  ])("%s", (_name, index, to, expected) => {
    expect(pageAfter(page, moveBlock(index, to))).toEqual(expected);
  });
});

it("deleting takes the children too", () => {
  expect(pageAfter(selecting(page, [1, 0]), deleteBlocks)).toEqual(["a", ">d", "e", ">f"]);
  expect(pageAfter(selecting(page, [2, 0], [4, 1]), deleteBlocks)).toEqual(["a", ">b"]);
});

it("a copy goes below the original and its children, without their ids, and is selected", () => {
  const copied = after(selecting(page, [1, 1]), duplicateBlocks);
  expect(copied && shownPage(copied)).toEqual(["a", ">b", ">>c", ">b", ">>c", ">d", "e", ">f"]);
  expect(copied && caretOf(copied)).toEqual([null, 1]);
});

it("a copy of a block has the words of it, no comment on them, and a mention of its own", () => {
  const doc = schema.nodeFromJSON({ type: "doc", content: notedBlocks });
  const copied = after(selecting(EditorState.create({ doc }), [0, 2]), duplicateBlocks);
  const [original, copy, below] = copied?.doc.children ?? [];
  expect(piecesOf(original)).toEqual(notedPieces);
  const pieces = piecesOf(copy);
  expect(pieces.slice(0, 3)).toEqual(["buy ", "eggs:bold", " with "]);
  expect(pieces[3]).toMatch(/^@[0-9a-z]{12}$/);
  expect(copy?.lastChild?.attrs["userId"]).toBe(original?.lastChild?.attrs["userId"]);
  expect(below?.textContent).toBe("later");
});
