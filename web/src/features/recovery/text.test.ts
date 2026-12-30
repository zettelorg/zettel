import { describe, expect, it } from "vitest";

import type { Block, BlockContent, Inline } from "@/api/types";
import { testId } from "@/test/ids";

import { blocksAsText, headingLevels } from "./text";

const plain = (text: string): Inline => ({ type: "text", text, marks: [] });
const block = (content: BlockContent, indent = 0): Block => ({ id: null, indent, content });
const para = (text: string, indent = 0) =>
  block({ type: "paragraph", text: [plain(text)] }, indent);

const plan = testId("PageId", 7);
const names = { title: (id: string) => (id === plan ? "Plan" : null) };
const asText = (blocks: Block[]) => blocksAsText(blocks, names);

describe("a page as plain text", () => {
  it("is its lines, one block to a line", () => {
    expect(asText([para("One"), para("Two")])).toBe("One\nTwo");
  });

  it("keeps what kind of line each is, in the marks that plain text has", () => {
    expect(
      asText([
        block({ type: "heading", level: "two", text: [plain("Week")] }),
        block({ type: "bulleted", text: [plain("Bread")] }),
        block({ type: "numbered", start: null, text: [plain("First")] }),
        block({ type: "numbered", start: null, text: [plain("Second")] }),
        block({ type: "todo", state: "open", text: [plain("Call")] }),
        block({ type: "todo", state: "done", text: [plain("Pay")] }),
        block({ type: "quote", text: [plain("So it goes")] }),
        block({ type: "divider" }),
        block({
          type: "code",
          language: null,
          long_lines: "scroll",
          text: "let a = 1;\nlet b = 2;",
        }),
        block({ type: "html", height: null, text: "<b>source</b>" }),
      ]),
    ).toBe(
      [
        "## Week",
        "- Bread",
        "1. First",
        "2. Second",
        "[ ] Call",
        "[x] Pay",
        "> So it goes",
        "---",
        "let a = 1;",
        "let b = 2;",
        "<b>source</b>",
      ].join("\n"),
    );
  });

  it("starts a numbered list where it says, and anew after something else", () => {
    expect(
      asText([
        block({ type: "numbered", start: 4, text: [plain("Four")] }),
        block({ type: "numbered", start: null, text: [plain("Five")] }),
        para("Between"),
        block({ type: "numbered", start: null, text: [plain("One")] }),
      ]),
    ).toBe("4. Four\n5. Five\nBetween\n1. One");
  });

  it("moves what is nested in by two spaces a level", () => {
    expect(asText([para("Top"), para("Inside", 1), para("Deeper", 2)])).toBe(
      "Top\n  Inside\n    Deeper",
    );
  });

  it("writes a line break as one, a linked page by its title, and a person as somebody", () => {
    const line: Inline[] = [
      plain("See "),
      { type: "page_link", page_id: plan },
      { type: "line_break" },
      { type: "page_link", page_id: testId("PageId", 99) },
      plain(" with "),
      { type: "mention", id: null, user_id: testId("UserId", 3) },
    ];
    expect(asText([block({ type: "paragraph", text: line })])).toBe(
      "See Plan\na page that you cannot open with @somebody",
    );
  });

  it("names a picture and a file, since their bytes are no text", () => {
    expect(
      asText([
        block({
          type: "image",
          file_id: null,
          alt: "The garden in May",
          width: null,
          align: "start",
        }),
        block({ type: "image", file_id: null, alt: "", width: null, align: "start" }),
        block({ type: "file", file_id: null, name: "plan.pdf" }),
        block({ type: "page_link", page_id: plan }),
      ]),
    ).toBe("[Picture: The garden in May]\n[Picture]\n[File: plan.pdf]\nPlan");
  });

  it("writes a table row by row, with a tab between the cells", () => {
    const cell = (text: string) => ({
      kind: "data" as const,
      columns: 1,
      rows: 1,
      text: [plain(text)],
    });
    const table: BlockContent = {
      type: "table",
      rows: [{ cells: [cell("Day"), cell("Soup")] }, { cells: [cell("Mon"), cell("Leek")] }],
    };
    expect(asText([block(table)])).toBe("Day\tSoup\nMon\tLeek");
  });

  it("has the words of a link that is shown as a preview or a player, as of any other line", () => {
    const words = (text: string, href: string): Inline[] => [
      { type: "text", text, marks: [{ type: "link", href }] },
    ];
    expect(
      asText([
        block({
          type: "link_preview",
          text: words("Our plan for June", "https://example.org/trip"),
        }),
        block({ type: "embed", text: words("The film", "https://vimeo.com/76979871") }),
      ]),
    ).toBe("Our plan for June\nThe film");
  });

  it("keeps the text of what Zettel has no block for", () => {
    expect(asText([block({ type: "unsupported", name: "embed", text: "a video" })])).toBe(
      "a video",
    );
  });
});

describe("the headings of a version, among those of the page it is shown on", () => {
  const head = (level: "one" | "two" | "three") =>
    block({ type: "heading", level, text: [plain("A heading")] });

  it("begin one below the heading they stand under, whatever level the first one has", () => {
    expect(headingLevels([head("two"), para("text"), head("three")], 2)).toEqual([3, 0, 4]);
    expect(headingLevels([head("three")], 2)).toEqual([3]);
  });

  it("never go deeper by more than one step at a time, and come back up freely", () => {
    expect(headingLevels([head("one"), head("three"), head("three"), head("one")], 2)).toEqual([
      3, 4, 4, 3,
    ]);
  });

  it("keep two headings of one level on one level", () => {
    expect(headingLevels([head("two"), head("two"), head("one")], 2)).toEqual([3, 3, 3]);
  });
});
