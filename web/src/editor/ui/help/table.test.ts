import { describe, expect, it } from "vitest";

import type { TableRow } from "@/api/types";

import { Rng } from "../../fuzz/rng";
import { closePagesAfterEach, type OpenPage, openPage } from "../testing";
import { aboutOf, placeNow } from "./followed";
import { replace, THREAD, wordsWith } from "./replacing";
import { markWords } from "./testing";

closePagesAfterEach();

describe("a table that is marked", () => {
  const cell = (text: string) => ({ type: "tableCell", content: [{ type: "text", text }] });
  /** A page with a table of two columns between two lines. */
  function withTable(rows: [string, string][]): OpenPage {
    const page = openPage(["Above", "Below"]);
    page.editor.commands.insertContentAt(page.editor.state.doc.firstChild?.nodeSize ?? 0, {
      type: "table",
      attrs: { id: "t1" },
      content: rows.map((row) => ({ type: "tableRow", content: row.map(cell) })),
    });
    return page;
  }
  const rowsOf = ({ editor }: OpenPage) =>
    editor.state.doc.child(1).children.map((row) => row.children.map((one) => one.textContent));
  const changeRows = (page: OpenPage, change: (rows: TableRow[]) => TableRow[]) =>
    replace(page, (blocks) =>
      blocks.map((block) =>
        block.content.type === "table"
          ? { ...block, content: { type: "table", rows: change(block.content.rows) } }
          : block,
      ),
    );

  it("keeps the comments of its rows when one comes, goes or moves", () => {
    const rows: [string, string][] = [
      ["Milk", "2"],
      ["Bread", "1"],
      ["Tea", "5"],
    ];
    const none: TableRow[] = [];
    for (const [change, said] of [
      [(all: TableRow[]) => all.slice(1), ["Bread", "Tea"]],
      [(all: TableRow[]) => all.slice(0, 1).concat(all), ["Milk", "Milk", "Bread", "Tea"]],
      [(all: TableRow[]) => all.toReversed(), ["Tea", "Bread", "Milk"]],
      [(all: TableRow[]) => none.concat(all.slice(2), all.slice(0, 2)), ["Tea", "Milk", "Bread"]],
    ] as const) {
      const page = withTable(rows);
      markWords(page, "Bread");
      page.editor.commands.setMark("comment", { threadId: THREAD });
      markWords(page, "Above", "Below");
      changeRows(page, change);
      expect(rowsOf(page).map(([first]) => first)).toEqual(said);
      expect(wordsWith(page, "comment")).toBe("Bread");
    }
  });

  it("keeps the comments of a row that is worded anew beside one that goes", () => {
    const page = withTable([
      ["Milk", "2 bottles"],
      ["Bread", "one loaf"],
    ]);
    markWords(page, "loaf");
    page.editor.commands.setMark("comment", { threadId: THREAD });
    markWords(page, "Above", "Below");
    changeRows(page, (all) => {
      const [row] = structuredClone(all.slice(1));
      const piece = row?.cells[0]?.text[0];
      if (piece?.type === "text") piece.text = "Rye bread";
      return row ? [row] : [];
    });
    expect(rowsOf(page)).toEqual([["Rye bread", "one loaf"]]);
    expect(wordsWith(page, "comment")).toBe("loaf");
  });

  it("is marked as a whole where a part of it is, before anything is sent", () => {
    const page = withTable([
      ["Milk", "2"],
      ["Bread", "1"],
    ]);
    const { editor } = page;
    markWords(page, "Above", "Milk");
    const { from, to } = editor.state.selection;
    const about = aboutOf(editor.state, { is: "marked", range: { from, to } });
    expect(JSON.stringify(about?.is === "marked" && about.blocks)).toContain("Bread");
    const now = about && placeNow(editor.state, about);
    expect(now && editor.state.doc.textBetween(now.from, now.to, " ")).toBe("Above Milk 2 Bread 1");
  });

  it("becomes whatever rows are suggested", () => {
    const random = new Rng(5);
    for (let turn = 0; turn < 60; turn++) {
      const some = (): [string, string][] =>
        Array.from({ length: 1 + random.int(5) }, () => [
          random.pick(["a b", "b c", "c", "d a"]),
          random.pick(["1", "2"]),
        ]);
      const [old, now] = [some(), some()];
      const page = withTable(old);
      markWords(page, "Above", "Below");
      changeRows(page, () =>
        now.map((row) => ({
          cells: row.map((text) => ({
            kind: "data",
            columns: 1,
            rows: 1,
            text: [{ type: "text", text, marks: [] }],
          })),
        })),
      );
      expect(rowsOf(page), JSON.stringify(old)).toEqual(now);
    }
  });
});
