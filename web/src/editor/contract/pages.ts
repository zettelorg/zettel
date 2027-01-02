import type { JSONContent } from "@tiptap/core";

/** A page as the editor has it, and the blocks the server has to read from what is stored. */
export interface PageCase {
  name: string;
  content: JSONContent[];
  blocks: unknown[];
}

const page = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
const file = "0190b2f0-7c3a-7e4b-9a51-0242ac120003";
const user = "0190b2f0-7c3a-7e4b-9a51-0242ac120001";
const view = "0190b2f0-7c3a-7e4b-9a51-0242ac120004";
/** Two comment threads. The server reads a mark only with the id of one, in these letters. */
export const threads = {
  first: "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1",
  second: "0190b2f0-7c3a-7e4b-9a51-0242ac1200a2",
};

const text = (id: string, attrs: Record<string, unknown>, ...content: JSONContent[]) => ({
  type: "textBlock",
  attrs: { id, ...attrs },
  content,
});
const words = (value: string, ...marks: Required<JSONContent>["marks"]): JSONContent => ({
  type: "text",
  text: value,
  marks,
});
/** A block of the server, with plain text unless it says something else. */
const block = (id: string, indent: number, content: object) => ({ id, indent, content });
const plain = (value: string) => [{ type: "text", text: value, marks: [] }];

const trip = "https://example.org/trip";
const video = "https://vimeo.com/76979871";
const to = (href: string) => ({ type: "link", attrs: { href } });

const everyBlock: PageCase = {
  name: "every-block",
  content: [
    text("a", {}, words("A paragraph with an emoji 👩‍💻")),
    text("b", { kind: "heading", level: 1 }, words("A heading")),
    text("c", { kind: "bulleted" }, words("A bullet")),
    text("d", { kind: "numbered", start: 4, indent: 1 }, words("Four")),
    text("e", { kind: "numbered", indent: 1 }, words("Five")),
    text("f", { kind: "todo", indent: 2 }, words("Open")),
    text("g", { kind: "todo", checked: true }, words("Done")),
    text("h", { kind: "toggle" }),
    text("i", { kind: "quote" }, words("A quote")),
    text("j", { kind: "callout", icon: "💡", color: "amber" }, words("A callout")),
    {
      type: "codeBlock",
      attrs: { id: "k", language: "rust", longLines: "wrap" },
      content: [words("fn main() {\n}\n")],
    },
    {
      type: "codeBlock",
      attrs: { id: "q", language: "html", view: "html", height: 240 },
      content: [words("<h1>Trip</h1>\n")],
    },
    { type: "divider", attrs: { id: "l" } },
    { type: "contents", attrs: { id: "l1" } },
    {
      type: "image",
      attrs: { id: "m", fileId: file, alt: "A lighthouse", width: 50, align: "end" },
    },
    { type: "file", attrs: { id: "n", fileId: file, name: "report.pdf" } },
    { type: "pageBlock", attrs: { id: "o", pageId: page } },
    { type: "databaseBlock", attrs: { id: "u", pageId: page, viewId: view } },
    { type: "databaseBlock", attrs: { id: "v", pageId: page } },
    {
      type: "table",
      attrs: { id: "p", indent: 1 },
      content: [
        { type: "tableRow", content: [{ type: "tableHeader", content: [words("Name")] }] },
        { type: "tableRow", content: [{ type: "tableCell", attrs: { colspan: 2 } }] },
      ],
    },
    // A line that is one link, whatever it says and however it looks, and the space behind it.
    text(
      "r",
      { kind: "link_preview" },
      words("The trip ", to(trip)),
      words("there", { type: "bold" }, to(trip)),
      words(" "),
    ),
    text("s", { kind: "embed", indent: 1 }, words(video, to(video))),
    // One that is more than its link is a line like any other.
    text("t", { kind: "link_preview" }, words("See "), words(trip, to(trip))),
  ],
  blocks: [
    block("a", 0, { type: "paragraph", text: plain("A paragraph with an emoji 👩‍💻") }),
    block("b", 0, { type: "heading", level: "one", text: plain("A heading") }),
    block("c", 0, { type: "bulleted", text: plain("A bullet") }),
    block("d", 1, { type: "numbered", start: 4, text: plain("Four") }),
    block("e", 1, { type: "numbered", start: null, text: plain("Five") }),
    block("f", 2, { type: "todo", state: "open", text: plain("Open") }),
    block("g", 0, { type: "todo", state: "done", text: plain("Done") }),
    block("h", 0, { type: "toggle", text: [] }),
    block("i", 0, { type: "quote", text: plain("A quote") }),
    block("j", 0, { type: "callout", icon: "💡", color: "amber", text: plain("A callout") }),
    block("k", 0, {
      type: "code",
      language: "rust",
      long_lines: "wrap",
      text: "fn main() {\n}\n",
    }),
    block("q", 0, { type: "html", height: 240, text: "<h1>Trip</h1>\n" }),
    block("l", 0, { type: "divider" }),
    block("l1", 0, { type: "contents" }),
    block("m", 0, { type: "image", file_id: file, alt: "A lighthouse", width: 50, align: "end" }),
    block("n", 0, { type: "file", file_id: file, name: "report.pdf" }),
    block("o", 0, { type: "page_link", page_id: page }),
    block("u", 0, { type: "database", page_id: page, view_id: view }),
    block("v", 0, { type: "database", page_id: page, view_id: null }),
    block("p", 1, {
      type: "table",
      rows: [
        { cells: [{ kind: "header", columns: 1, rows: 1, text: plain("Name") }] },
        { cells: [{ kind: "data", columns: 2, rows: 1, text: [] }] },
      ],
    }),
    block("r", 0, {
      type: "link_preview",
      text: [
        { type: "text", text: "The trip ", marks: [{ type: "link", href: trip }] },
        { type: "text", text: "there", marks: [{ type: "bold" }, { type: "link", href: trip }] },
        { type: "text", text: " ", marks: [] },
      ],
    }),
    block("s", 1, {
      type: "embed",
      text: [{ type: "text", text: video, marks: [{ type: "link", href: video }] }],
    }),
    block("t", 0, {
      type: "paragraph",
      text: [
        { type: "text", text: "See ", marks: [] },
        { type: "text", text: trip, marks: [{ type: "link", href: trip }] },
      ],
    }),
  ],
};

const inline: PageCase = {
  name: "inline",
  content: [
    text(
      "a",
      {},
      words(
        "all",
        { type: "bold" },
        { type: "italic" },
        { type: "underline" },
        { type: "strike" },
        { type: "code" },
        { type: "link", attrs: { href: "https://example.org" } },
        { type: "color", attrs: { text: "rose", background: null } },
        { type: "comment", attrs: { threadId: threads.first } },
      ),
      { type: "hardBreak" },
      { type: "mention", attrs: { id: "m1", userId: user } },
      { type: "pageLink", attrs: { pageId: page } },
      words("x^2", { type: "math" }),
      words("not a link", { type: "link", attrs: { href: "javascript:alert(1)" } }),
    ),
  ],
  blocks: [
    block("a", 0, {
      type: "paragraph",
      text: [
        {
          type: "text",
          text: "all",
          marks: [
            { type: "bold" },
            { type: "italic" },
            { type: "underline" },
            { type: "strike" },
            { type: "code" },
            { type: "link", href: "https://example.org" },
            { type: "color", text: "rose", background: null },
            { type: "comment", thread_id: threads.first },
          ],
        },
        { type: "line_break" },
        { type: "mention", id: "m1", user_id: user },
        { type: "page_link", page_id: page },
        { type: "text", text: "x^2", marks: [{ type: "math" }] },
        { type: "text", text: "not a link", marks: [] },
      ],
    }),
  ],
};

export const pageCases: PageCase[] = [everyBlock, inline];

/** What `editedPage` in the test leaves behind. */
export const editedBlocks = [
  block("x", 0, { type: "heading", level: "two", text: plain("Plan") }),
  block("z", 0, { type: "todo", state: "open", text: plain("three!") }),
  block("y", 1, {
    type: "paragraph",
    text: [
      { type: "text", text: "t", marks: [{ type: "comment", thread_id: threads.first }] },
      {
        type: "text",
        text: "w",
        marks: [
          { type: "comment", thread_id: threads.first },
          { type: "comment", thread_id: threads.second },
        ],
      },
      { type: "text", text: "o", marks: [{ type: "comment", thread_id: threads.second }] },
    ],
  }),
];
