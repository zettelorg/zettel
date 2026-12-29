import { describe, expect, it } from "vitest";

import { limits } from "@/api/limits";
import { PAGE_TITLE_MAX } from "@/api/single-line";
import { aPageVersion } from "@/test/history";

import { onPage } from "./capture-setup";
import { isBlank, isTextOf, mustFit, NotSaved, paragraphsOf, textOf, titleOf } from "./note";

const EMPTY = { type: "paragraph" as const, text: [] };

const textsOf = (text: string) =>
  paragraphsOf(text).map(({ content }) =>
    content.type === "paragraph" ? content.text : "not a paragraph",
  );

describe("the text of a note as blocks", () => {
  it("is a paragraph for each line that says something, however lines end", () => {
    expect(textsOf("Milk\nBread\r\n\r\n  \nCall the plumber\rToday")).toEqual(
      ["Milk", "Bread", "Call the plumber", "Today"].map((text) => [
        { type: "text", text, marks: [] },
      ]),
    );
  });

  it("is new blocks at the top level, and nothing but paragraphs", () => {
    expect(paragraphsOf("one\ntwo")).toEqual([
      {
        id: null,
        indent: 0,
        content: { type: "paragraph", text: [{ type: "text", text: "one", marks: [] }] },
      },
      {
        id: null,
        indent: 0,
        content: { type: "paragraph", text: [{ type: "text", text: "two", marks: [] }] },
      },
    ]);
  });

  it.each([
    "# Not a heading",
    "- not a list",
    "**not bold** and [no link](https://example.org)",
    "<b>no markup</b>",
    "  an indent at the start stays",
  ])("is the same letters on the page: %s", (line) => {
    expect(textsOf(line)).toEqual([[{ type: "text", text: line, marks: [] }]]);
  });

  it("is nothing for a text that says nothing", () => {
    expect(paragraphsOf("")).toEqual([]);
    expect(paragraphsOf(" \n\t\n\r\n")).toEqual([]);
  });

  it("takes the place of what is on the page, and only of the version that was read", () => {
    const blocks = paragraphsOf("one");
    expect(textOf(blocks, null)).toEqual({ mode: "replace", blocks, expected: null });
    const read = aPageVersion("a");
    expect(textOf(blocks, read)).toEqual({ mode: "replace", blocks, expected: read });
  });
});

describe("the text of a page, compared with a note", () => {
  const note = paragraphsOf("Milk\nBread");

  it("is the note when it has the same lines, whatever the ids of its blocks", () => {
    expect(isTextOf(onPage("Milk", "Bread"), note)).toBe(true);
    expect(isTextOf([], [])).toBe(true);
  });

  it.each([
    ["a line more", onPage("Milk", "Bread", "Eggs")],
    ["a line less", onPage("Milk")],
    ["another line", onPage("Milk", "Butter")],
    ["another order", onPage("Bread", "Milk")],
    ["nothing", []],
    ["an indent", onPage("Milk", "Bread").map((block) => ({ ...block, indent: 1 }))],
    [
      "a heading",
      [
        {
          id: null,
          indent: 0,
          content: { type: "heading" as const, level: "one" as const, text: [] },
        },
        ...onPage("Bread"),
      ],
    ],
    [
      "bold letters",
      onPage("Milk", "Bread").map((block) => ({
        ...block,
        content: {
          type: "paragraph" as const,
          text: [{ type: "text" as const, text: "Milk", marks: [{ type: "bold" as const }] }],
        },
      })),
    ],
  ])("is not the note with %s", (_, there) => {
    expect(isTextOf(there, note)).toBe(false);
  });

  it("is blank without a block, and with paragraphs that say nothing", () => {
    expect(isBlank([])).toBe(true);
    expect(isBlank([...onPage("x")].map((block) => ({ ...block, content: EMPTY })))).toBe(true);
    expect(isBlank(onPage("x"))).toBe(false);
    expect(isBlank([{ id: null, indent: 0, content: { type: "divider" as const } }])).toBe(false);
  });
});

describe("the title of a note", () => {
  it("is what was typed as one, on one line and without the space around it", () => {
    expect(titleOf({ title: "  Shopping\tlist ", text: "Milk" })).toBe("Shopping list");
  });

  it("is the first line that says something when none was typed", () => {
    expect(titleOf({ title: " ", text: "\n\n  Call the plumber  \nbefore noon" })).toBe(
      "Call the plumber",
    );
  });

  it("is no longer than a title may be", () => {
    expect(titleOf({ title: "", text: "a".repeat(PAGE_TITLE_MAX + 20) })).toBe(
      "a".repeat(PAGE_TITLE_MAX),
    );
    expect(Array.from(titleOf({ title: "😀".repeat(PAGE_TITLE_MAX + 1), text: "" }))).toHaveLength(
      PAGE_TITLE_MAX,
    );
  });

  it("is empty for a note that says nothing", () => {
    expect(titleOf({ title: "", text: " \n " })).toBe("");
  });
});

describe("a text that no page can hold", () => {
  it("is refused before anything is sent, with the numbers", () => {
    const lines = "x\n".repeat(limits.page_blocks + 1);
    expect(() => {
      mustFit(paragraphsOf(lines));
    }).toThrow(new NotSaved("A page holds 20,000 paragraphs, and this text has 20,001."));
  });

  it("is refused when it is more than one request may carry", () => {
    const long = "x".repeat(limits.body_request_bytes);
    expect(() => {
      mustFit(paragraphsOf(long));
    }).toThrow(new NotSaved("This text is too long for one page."));
  });

  it("passes for as many paragraphs as a page holds", () => {
    expect(() => {
      mustFit(paragraphsOf("x\n".repeat(limits.page_blocks)));
    }).not.toThrow();
  });
});
