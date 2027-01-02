import { TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import type { Block, Inline, PageId, UserId, ViewId } from "@/api/types";
import { testId } from "@/test/ids";

import { idAt, runAsStep } from "../steps";
import { closePagesAfterEach, type OpenPage, openPage, shown } from "../testing";
import { replaceMarked } from "./apply";
import { goOn, insertBelow } from "./below";
import { aboutOf } from "./followed";
import { bullet, ids, kinds, lines, replace, reworded, THREAD, wordsWith } from "./replacing";
import { markWords, paragraph } from "./testing";
import { nodesOf } from "./toPage";

closePagesAfterEach();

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

  it("makes a list of one paragraph from its first line on", () => {
    const page = openPage(["Milk, bread and tea"]);
    markWords(page, "Milk, bread and tea");
    replace(page, () => [bullet("Milk"), bullet("Bread"), bullet("Tea")]);
    expect(kinds(page)).toEqual(["bulleted", "bulleted", "bulleted"]);
    expect(lines(page)).toEqual(["Milk", "Bread", "Tea"]);
  });

  it("leaves what was not marked of a line by itself beside a list", () => {
    const page = openPage(["Buy milk and bread today"]);
    markWords(page, "milk and bread");
    replace(page, () => [bullet("milk"), bullet("bread")]);
    expect(lines(page)).toEqual(["Buy ", "milk", "bread", " today"]);
    expect(kinds(page)).toEqual(["paragraph", "bulleted", "bulleted", "paragraph"]);
  });

  it("puts new blocks as deep as those that they came with", () => {
    const page = openPage(["Trip", ">Teh plan", ">>Go", "End"]);
    markWords(page, "Teh plan", "Go");
    replace(page, (blocks) => {
      expect(blocks.map(({ indent }) => indent)).toEqual([0, 1]);
      return [paragraph("First"), ...blocks, { ...paragraph("Last"), indent: 1 }];
    });
    expect(shown(page)).toEqual(["Trip", ">First", ">Teh plan", ">>Go", ">>Last", "End"]);
  });

  it("gives other words the comment and the colour that all of those before them had", () => {
    const page = openPage(["One big dog", "Two big cats and more"]);
    const { editor } = page;
    markWords(page, "big dog");
    editor.commands.setMark("comment", { threadId: THREAD });
    markWords(page, "cats");
    editor.commands.setMark("color", { text: "rose", background: null });
    markWords(page, "One", "more");
    replace(page, (blocks) =>
      [...reworded("big dog", "small horse")(blocks)].map(
        (block) => reworded("cats and", "lions or")([block])[0] ?? block,
      ),
    );
    expect(lines(page)).toEqual(["One small horse", "Two big lions or more"]);
    expect(wordsWith(page, "comment")).toBe("small horse");
    expect(wordsWith(page, "color")).toBe("lions");
  });

  it("is new mentions with ids, and leaves one that was there as it was", () => {
    const page = openPage([""]);
    const { editor } = page;
    const [ana, ben] = [testId("UserId", 1), testId("UserId", 2)];
    editor.commands.insertContent([
      { type: "text", text: "Ask " },
      { type: "mention", attrs: { id: "m1", userId: ana } },
      { type: "text", text: " now" },
    ]);
    const marked = { from: 1, to: editor.state.doc.content.size - 1 };
    const mention = (user_id: UserId, id: string | null): Inline => ({
      type: "mention",
      id: id === null ? null : parseText("BlockId", id),
      user_id,
    });
    const text = [mention(ana, "m1"), mention(ben, null), mention(ana, "m1")];
    const block: Block = { ...paragraph(""), content: { type: "paragraph", text } };
    const tr = replaceMarked(editor.state, marked, nodesOf(editor.schema, [block]));
    if (tr) editor.view.dispatch(tr);
    const ids = editor.state.doc.firstChild?.children.map(({ attrs }): unknown => attrs["id"]);
    expect(ids).toHaveLength(3);
    expect(ids).toContain("m1");
    expect(ids).not.toContain(null);
    expect(new Set(ids).size).toBe(3);
  });

  it("leaves a block of a newer version where it is", () => {
    const page = openPage(["One", "pageBlock:", "Two"]);
    markWords(page, "One", "Two");
    replace(page, (blocks) => {
      expect(blocks).toHaveLength(2);
      return [paragraph("All of it")];
    });
    expect(page.editor.state.doc.children.map(({ type }) => type.name)).toContain("pageBlock");
    expect(lines(page).join("")).toBe("All of it");
  });

  it("keeps what only the page knows of blocks that change places", () => {
    const page = openPage(["callout:Zebra", "Ape", "image:", "End"]);
    const { editor } = page;
    editor.commands.command(({ tr }) => {
      tr.setNodeAttribute(0, "icon", "🦓");
      const image = tr.doc.child(0).nodeSize + tr.doc.child(1).nodeSize;
      tr.setNodeAttribute(image, "width", 40);
      tr.setNodeAttribute(image, "fileId", testId("FileId", 1));
      return true;
    });
    markWords(page, "Zebra");
    editor.commands.setMark("comment", { threadId: THREAD });
    markWords(page, "Zebra", "End");
    replace(page, (blocks) => blocks.slice(0, 3).toReversed().concat(blocks.slice(3)));
    const [image, ape, zebra] = editor.state.doc.children;
    expect(ids(page)).toEqual(["b2", "b1", "b0", "b3"]);
    expect(image?.attrs["width"]).toBe(40);
    expect(ape?.textContent).toBe("Ape");
    expect(zebra?.attrs["icon"]).toBe("🦓");
    expect(wordsWith(page, "comment")).toBe("Zebra");
  });

  it("shows another view of a database, or another database, where the block stays", () => {
    const [tasks, trips] = [testId("PageId", 1), testId("PageId", 2)];
    const [board, table] = [testId("ViewId", 1), testId("ViewId", 2)];
    const after = (page_id: PageId, view_id: ViewId | null) => {
      const page = openPage(["One", "databaseBlock:", "Two"]);
      page.editor.commands.command(({ tr }) => {
        const at = tr.doc.child(0).nodeSize;
        tr.setNodeAttribute(at, "pageId", tasks).setNodeAttribute(at, "viewId", board);
        return true;
      });
      markWords(page, "One", "Two");
      replace(page, (blocks) =>
        blocks.map((block) =>
          block.content.type === "database"
            ? { ...block, content: { type: "database", page_id, view_id } }
            : block,
        ),
      );
      const block = page.editor.state.doc.child(1);
      return ["id", "pageId", "viewId"].map((name): unknown => block.attrs[name]);
    };
    expect(after(tasks, table)).toEqual(["b1", tasks, table]);
    expect(after(trips, table)).toEqual(["b1", trips, table]);
    // The view of the one before is none of this one.
    expect(after(trips, null)).toEqual(["b1", trips, null]);
    // What a suggestion does not say stays.
    expect(after(tasks, null)).toEqual(["b1", tasks, board]);
  });

  it("puts a block in no other depth because one before it was not sent", () => {
    const page = openPage(["Lead", ">A", ">>One", ">pageBlock:", ">>Two"]);
    markWords(page, "One", "Two");
    const before = page.editor.state.doc;
    replace(page, (blocks) => {
      expect(blocks.map(({ indent }) => indent)).toEqual([0, 0]);
      return blocks;
    });
    expect(page.editor.state.doc.eq(before)).toBe(true);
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

  it("stands below a heading, a toggle and a link, and never goes on in one", () => {
    for (const kind of ["heading", "toggle", "embed"]) {
      const page = openPage([`${kind}:Trip`, "End"]);
      put(page, goOn, 0, [paragraph("We left at noon.")]);
      expect(lines(page), kind).toEqual(["Trip", "We left at noon.", "End"]);
    }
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

describe("what stands before a place", () => {
  const sentFrom = (page: OpenPage, index: number): Block[] => {
    const block = idAt(page.editor, index);
    const about = block && aboutOf(page.editor.state, { is: "below", block, task: null });
    return about?.is === "below" ? about.before : [];
  };

  it("is the last rows of a table that is too large", () => {
    const page = openPage(["Above"]);
    const { editor } = page;
    const cell = (text: string) => ({ type: "tableCell", content: [{ type: "text", text }] });
    const rows = Array.from({ length: 400 }, (_, n) => ({
      type: "tableRow",
      content: [cell(`Row ${n}`), cell("something long enough")],
    }));
    editor.commands.insertContentAt(editor.state.doc.content.size, {
      type: "table",
      content: rows,
    });
    const sent = sentFrom(page, 1);
    expect(JSON.stringify(sent.at(-1))).toContain("Row 399");
    const letters = [...JSON.stringify(sent).matchAll(/"text":"([^"]*)"/gu)].map(
      ([, said]) => said,
    );
    const size = letters.join("").length;
    expect(size).toBeGreaterThan(1500);
    expect(size).toBeLessThanOrEqual(2000);
  });

  it("begins with no half of an emoji", () => {
    for (const more of ["", "a", "ab", "abc", "abcd"]) {
      const page = openPage(["👩‍💻".repeat(600) + more]);
      const said = JSON.stringify(sentFrom(page, 0));
      expect(said).toContain('"text":"👩‍💻');
    }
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
