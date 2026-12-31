import { TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import type { Block } from "@/api/types";
import { testId } from "@/test/ids";

import { idAt, runAsStep } from "../steps";
import { closePagesAfterEach, type OpenPage, openPage } from "../testing";
import { goOn, insertBelow, replaceMarked } from "./apply";
import { aboutOf, blocksIn } from "./followed";
import { markWords, paragraph } from "./testing";
import { nodesOf } from "./toPage";

closePagesAfterEach();

const lines = ({ editor }: OpenPage) => editor.state.doc.children.map((node) => node.textContent);
const ids = ({ editor }: OpenPage) =>
  editor.state.doc.children.map((node): unknown => node.attrs["id"]);

/** Puts the blocks in the place of what is marked, as the button does. */
function replace(page: OpenPage, change: (blocks: Block[]) => Block[]): void {
  const { editor } = page;
  const { from, to } = editor.state.selection;
  const nodes = nodesOf(editor.schema, change(blocksIn(editor.state, { from, to })));
  runAsStep(editor, "help", (state, dispatch) => {
    const tr = replaceMarked(state, { from, to }, nodes);
    if (tr) dispatch?.(tr);
    return tr !== null;
  });
}

const reworded =
  (old: string, now: string) =>
  (blocks: Block[]): Block[] =>
    // JSON.parse gives back what was a block before.
    blocks
      .map((block) => structuredClone(block))
      .map((block) => {
        if ("text" in block.content && Array.isArray(block.content.text))
          for (const piece of block.content.text)
            if (piece.type === "text") piece.text = piece.text.replaceAll(old, now);
        return block;
      });

describe("a suggestion in the place of marked text", () => {
  it("leaves the words that stay with all that is on them", () => {
    const page = openPage(["Teh plan is good"]);
    const { editor } = page;
    markWords(page, "plan");
    const thread = "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1";
    editor.commands.setMark("comment", { threadId: thread });
    editor.commands.setMark("color", { text: "rose", background: null });
    markWords(page, "Teh", "good");
    replace(page, reworded("Teh", "The"));
    expect(lines(page)).toEqual(["The plan is good"]);
    const marks: Record<string, string[]> = {};
    editor.state.doc.descendants((node) => {
      if (node.isText) marks[node.text ?? ""] = node.marks.map(({ type }) => type.name).toSorted();
    });
    expect(marks["plan"]).toEqual(["color", "comment"]);
  });

  it("is one step, which one undo takes back", () => {
    const page = openPage(["One line", "todo:Another line", "The end"]);
    markWords(page, "line", "Another");
    const before = page.editor.state.doc;
    replace(page, (blocks) => [
      ...reworded("line", "row")(blocks).slice(0, 1),
      paragraph("Between"),
      ...reworded("Another", "One more")(blocks).slice(1),
    ]);
    expect(lines(page)).toEqual(["One row", "Between", "One more line", "The end"]);
    expect([ids(page)[0], ids(page)[2], ids(page)[3]]).toEqual(["b0", "b1", "b2"]);
    page.editor.commands.undo();
    expect(page.editor.state.doc.eq(before)).toBe(true);
  });

  it("takes away blocks that it does not have, and no word beside the marked ones", () => {
    const page = openPage(["Keep this, drop that", "Gone", "Drop, keep"]);
    markWords(page, "drop that", "Drop");
    replace(page, (blocks) => reworded("drop that", "and this")(blocks).slice(0, 1));
    expect(lines(page).join("|")).toBe("Keep this, and this|, keep");
  });

  it("makes several lines of the middle of one", () => {
    const page = openPage(["Before the words after"]);
    markWords(page, "the words");
    replace(page, () => [paragraph("one"), paragraph("two")]);
    expect(lines(page)).toEqual(["Before one", "two after"]);
  });

  it("stays in its cell of a table, on several lines", () => {
    const page = openPage(["Text"]);
    const { editor } = page;
    const cell = (text: string) => ({ type: "tableCell", content: [{ type: "text", text }] });
    editor.commands.insertContentAt(editor.state.doc.content.size, {
      type: "table",
      content: [{ type: "tableRow", content: [cell("Milk and bread"), cell("2")] }],
    });
    markWords(page, "Milk and bread");
    replace(page, () => [paragraph("Milk"), paragraph("Bread")]);
    const table = editor.state.doc.lastChild;
    expect(table?.childCount).toBe(1);
    expect(table?.firstChild?.firstChild?.children.map(({ type }) => type.name)).toEqual([
      "text",
      "hardBreak",
      "text",
    ]);
  });

  it("changes the cells of a table that is marked with other blocks", () => {
    const page = openPage(["Above", "Below"]);
    const { editor } = page;
    const cell = (text: string) => ({ type: "tableCell", content: [{ type: "text", text }] });
    editor.commands.insertContentAt(editor.state.doc.firstChild?.nodeSize ?? 0, {
      type: "table",
      attrs: { id: "t1" },
      content: [{ type: "tableRow", content: [cell("Teh milk"), cell("Two")] }],
    });
    markWords(page, "Above", "Below");
    replace(page, (blocks) =>
      blocks.map((block) => {
        if (block.content.type !== "table") return block;
        const copy = structuredClone(block.content);
        const piece = copy.rows[0]?.cells[0]?.text[0];
        if (piece?.type === "text") piece.text = "The milk";
        return { ...block, content: copy };
      }),
    );
    expect(lines(page)).toEqual(["Above", "The milkTwo", "Below"]);
    expect(ids(page)[1]).toBe("t1");
  });
});

describe("something new", () => {
  const put = (page: OpenPage, how: typeof goOn, pos: number, blocks: Block[]) =>
    runAsStep(page.editor, "help", (state, dispatch) => {
      const tr = how(state, pos, nodesOf(page.editor.schema, blocks));
      if (tr) dispatch?.(tr);
      return tr !== null;
    });

  it("goes on in its line, and stands below it from the second paragraph on", () => {
    const page = openPage(["We left at noon", ">And there"]);
    put(page, goOn, 0, [paragraph("and came home."), paragraph("Tired.")]);
    expect(lines(page)).toEqual(["We left at noon and came home.", "And there", "Tired."]);
  });

  it("takes the place of an empty line", () => {
    const page = openPage([""]);
    put(page, goOn, 0, [
      {
        ...paragraph("Soup"),
        content: { type: "bulleted", text: [{ type: "text", text: "Soup", marks: [] }] },
      },
    ]);
    expect(lines(page)).toEqual(["Soup"]);
  });

  it("stands below the marked text and what is under that, as a second piece of it", () => {
    const page = openPage(["toggle:Trip", ">Milk", "End"]);
    const { state } = page.editor;
    put(page, insertBelow, TextSelection.atStart(state.doc).from, [paragraph("Copy", "b0")]);
    expect(lines(page)).toEqual(["Trip", "Milk", "Copy", "End"]);
    expect(ids(page)[2]).not.toBe("b0");
  });

  it("has mentions of its own below the marked text", () => {
    const page = openPage(["Trip"]);
    const id = parseText("BlockId", "m1");
    const mention = { type: "mention", id, user_id: testId("UserId", 1) } as const;
    const block: Block = {
      id: null,
      indent: 0,
      content: { type: "paragraph", text: [mention] },
    };
    put(page, insertBelow, 1, [block]);
    const shown = page.editor.state.doc.child(1).firstChild;
    expect(shown?.type.name).toBe("mention");
    expect(shown?.attrs["userId"]).toBe(mention.user_id);
    expect(shown?.attrs["id"]).not.toBe("m1");
  });
});

it("takes along no more of what stands before a place than a model needs", () => {
  const sent = (lines: string[]) => {
    const page = openPage(lines);
    const block = idAt(page.editor, lines.length - 1);
    if (block === null) throw new Error("the block has no id");
    const about = aboutOf(page.editor.state, { is: "below", block, task: null });
    return about?.is === "below" ? about.before.map((one) => JSON.stringify(one).length) : [];
  };
  const long = "word ".repeat(1000);
  expect(sent(["Far above", "Above", "The end"])).toHaveLength(3);
  // Half of a line that is not the last one says nothing.
  expect(sent(["Far above", long, "The end"])).toHaveLength(1);
  const [only, ...others] = sent(["Far above", long]);
  expect(others).toEqual([]);
  expect(only).toBeLessThan(2200);
});
