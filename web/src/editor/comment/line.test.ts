import { Fragment, type Node } from "@tiptap/pm/model";
import { describe, expect, it } from "vitest";

import type { Inline, Mark } from "@/api/types";
import { testId } from "@/test/ids";

import { fromBase64 } from "../contract/base64";
import { pageCases } from "../contract/pages";
import { closeClientsAfterEach, openClient } from "../fuzz/pair";
import { storedPage } from "../fuzz/seed";
import { contentOf, lettersIn, lineOf, saysSomething } from "./line";

closeClientsAfterEach();

const at = (value: unknown, key: string): unknown =>
  typeof value === "object" && value !== null
    ? new Map<string, unknown>(Object.entries(value)).get(key)
    : undefined;

/** A text block of a stored page, beside the line that the server reads in it. */
interface Pair {
  node: Node;
  line: unknown[];
}

function pairsOf(update: Uint8Array, blocks: unknown): Pair[] {
  const { doc } = openClient(update).editor.state;
  const all: unknown[] = Array.isArray(blocks) ? blocks : [];
  const pairs: Pair[] = [];
  doc.forEach((node, _offset, index) => {
    const line: unknown = at(at(all[index], "content"), "text");
    if (node.type.name === "textBlock" && Array.isArray(line)) pairs.push({ node, line });
  });
  return pairs;
}

/** The pages that the server's tests wrote, each with the blocks that the server reads in it. */
const fromServer = Object.entries(
  import.meta.glob<unknown>("../contract/generated/rust-*.json", {
    eager: true,
    import: "default",
  }),
).map(([name, fixture]) => {
  const update = at(fixture, "update");
  if (typeof update !== "string") throw new Error(`${name} has no update`);
  return { name, pairs: () => pairsOf(fromBase64(update), at(fixture, "blocks")) };
});

/** The pages that the editor's tests wrote, each with the blocks that the server's tests find in it. */
const fromEditor = pageCases.map(({ name, content, blocks }) => ({
  name: `editor-${name}`,
  pairs: () => pairsOf(storedPage(content), blocks),
}));

const everyPiece = Object.keys({
  text: true,
  line_break: true,
  mention: true,
  page_link: true,
} satisfies Record<Inline["type"], true>);

const everyMark = Object.keys({
  bold: true,
  italic: true,
  underline: true,
  strike: true,
  code: true,
  link: true,
  color: true,
  comment: true,
  math: true,
} satisfies Record<Mark["type"], true>);

describe("a line of the editor, as the server reads it", () => {
  const seen = { pieces: new Set<string>(), marks: new Set<string>() };

  it.each([...fromServer, ...fromEditor])("$name", ({ pairs }) => {
    const all = pairs();
    expect(all.length).toBeGreaterThan(0);
    for (const { node, line } of all) {
      const read = lineOf(node);
      expect(read).toEqual(line);
      for (const piece of read) {
        seen.pieces.add(piece.type);
        if (piece.type === "text") for (const mark of piece.marks) seen.marks.add(mark.type);
      }
    }
  });

  it("was held against every kind of piece and of mark that a line can have", () => {
    expect([...seen.pieces].sort()).toEqual([...everyPiece].sort());
    expect([...seen.marks].sort()).toEqual([...everyMark].sort());
  });
});

describe("a line of the server, as the editor has it", () => {
  // What `lineOf` reads is the server's line, as the tests above say. Put back, it is the block again.
  it.each(fromServer)("$name", ({ pairs }) => {
    for (const { node } of pairs()) {
      const again = Fragment.fromJSON(node.type.schema, contentOf(lineOf(node)));
      expect(again.eq(node.content), node.textContent).toBe(true);
    }
  });

  it("has no text without letters", () => {
    expect(contentOf([{ type: "text", text: "", marks: [] }, { type: "line_break" }])).toEqual([
      { type: "hardBreak" },
    ]);
  });
});

const plain = (text: string): Inline => ({ type: "text", text, marks: [] });

describe("what is counted of a line", () => {
  it("is its letters as the server counts them: one for each character of Unicode", () => {
    // A woman, what joins the two, and a computer: three for the server, one for a reader.
    expect(lettersIn([plain("a👩‍💻"), { type: "line_break" }, plain("b")])).toBe(5);
    expect(lettersIn([{ type: "page_link", page_id: testId("PageId", 1) }])).toBe(0);
  });

  it.each([
    ["nothing", [], false],
    ["spaces and the end of a line", [plain(" \t"), { type: "line_break" }], false],
    ["a letter", [plain(" a")], true],
    ["a mention", [{ type: "mention", id: null, user_id: testId("UserId", 1) }], true],
    ["a link to a page", [{ type: "page_link", page_id: testId("PageId", 1) }], true],
  ] satisfies [string, Inline[], boolean][])("%s", (_name, line, says) => {
    expect(saysSomething(line)).toBe(says);
  });
});
