import { describe, expect, it } from "vitest";

import { closePagesAfterEach, shown } from "../testing";
import { cleanHtml } from "./clean";
import { DEEPEST, shallow } from "./depth";
import { gdocs } from "./fixtures/gdocs";
import { github } from "./fixtures/github";
import { notion } from "./fixtures/notion";
import { trilium } from "./fixtures/trilium";
import { word } from "./fixtures/word";
import { openForPaste, paste } from "./testing";

closePagesAfterEach();

const nested = (levels: number, words: string, tag = "div"): string =>
  `${`<${tag}>`.repeat(levels)}${words}${`</${tag}>`.repeat(levels)}`;

const count = (html: string, piece: string): number => html.split(piece).length - 1;

/** More than may be in each other. */
const MANY = DEEPEST + 100;

describe("HTML that is nested deeper than any document", () => {
  it("loses the elements below the last level, and keeps their words", () => {
    const cut = shallow(`${nested(DEEPEST + 50, "deep <b>words</b>")}<p>after</p>`);
    expect(count(cut, "<div>")).toBe(DEEPEST);
    expect(count(cut, "</div>")).toBe(DEEPEST);
    expect(cut).toContain("deep words");
    expect(cut.endsWith("<p>after</p>")).toBe(true);
  });

  // Without a clock, which other work on the machine would upset: what looks at all elements for each of them
  // takes minutes here, and runs into the limit of a test.
  it("is cut down with one look at each of a hundred thousand elements in each other", () => {
    const html = `${"<div>".repeat(100_000)}deep<img src="https://example.org/deep.png">`;
    const cleaned = cleanHtml(html);
    expect(count(cleaned, "<div>")).toBe(DEEPEST);
    expect(cleaned).toContain("deep");
  });

  it("is pasted as its words", () => {
    const page = openForPaste();
    paste(page, nested(5000, "deep words"));
    expect(shown(page)).toEqual(["deep words"]);
  });
});

describe("HTML as documents have it", () => {
  it.each([
    ["Google Docs", gdocs],
    ["GitHub", github],
    ["Notion", notion],
    ["Trilium", trilium],
    ["Word", word],
    ["a level less than the limit", nested(DEEPEST, "words")],
  ])("is left as it is: %s", (_name, html) => {
    expect(shallow(html)).toBe(html);
  });

  it("is no deeper for elements that hold nothing, or that end where the next one begins", () => {
    const breaks = `<p>${"line<br>".repeat(MANY)}</p>`;
    const items = `<ul>${"<li>item".repeat(MANY)}</ul>`;
    const cells = `<table>${"<tr><td>a</td><td>b</td></tr>".repeat(MANY)}</table>`;
    const paragraphs = "<p>one".repeat(MANY);
    for (const html of [breaks, items, cells, paragraphs]) expect(shallow(html)).toBe(html);
  });

  it("is read as a parser reads it: no tag in a comment, in a value or in a script is an element", () => {
    const filled = [
      `<!-- ${"<div>".repeat(MANY)} -->`,
      `<a title="${"<div>".repeat(MANY)}" href='>'>link</a>`,
      `<script>${"<div>".repeat(MANY)}</script>`,
      `<style>${"<div>".repeat(MANY)}</style>`,
      `<!---->${nested(DEEPEST, "words")}`,
    ];
    for (const html of filled) expect(shallow(html)).toBe(html);
    // A comment that ends at once is over: what follows it is counted.
    const after = shallow(`<!-->${nested(DEEPEST + 1, "words")}`);
    expect(count(after, "<div>")).toBe(DEEPEST);
  });

  it("is given up where a tag or a comment never ends, as a parser gives it up", () => {
    const open = `<p>words</p><div title="${"<div>".repeat(5000)}`;
    expect(shallow(open)).toBe(open);
    const comment = `<p>words</p><!-- ${"<div>".repeat(5000)}`;
    expect(shallow(comment)).toBe(comment);
    // Many such beginnings are still read once.
    const many = '<a b="'.repeat(50_000);
    const start = performance.now();
    expect(shallow(many)).toBe(many);
    expect(performance.now() - start).toBeLessThan(500);
  });

  it("loses a script that is too deep with all it holds", () => {
    const cut = shallow(`${"<div>".repeat(DEEPEST)}<script>let a = "<p>";</script>words`);
    expect(cut).toBe(`${"<div>".repeat(DEEPEST)}words`);
  });
});
