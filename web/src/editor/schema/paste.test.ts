import { expect, it } from "vitest";

import { pasteHtml } from "../fuzz/client";
import { closeClientsAfterEach, openClient } from "../fuzz/pair";
import { shownPage } from "../fuzz/page";
import { seedPage } from "../fuzz/seed";

closeClientsAfterEach();

function paste(html: string) {
  const { editor } = openClient(seedPage([]));
  pasteHtml({ editor }, html);
  return editor;
}

const pasted = (html: string) => shownPage(paste(html).state);

it("reads headings 4 to 6 as 3", () => {
  const { doc } = paste("<h1>a</h1><h3>b</h3><h4>c</h4><h6>d</h6>").state;
  expect(doc.children.map(({ attrs }): unknown => attrs["level"])).toEqual([1, 3, 3, 3]);
  expect(doc.children.map(({ textContent }) => textContent)).toEqual(["a", "b", "c", "d"]);
});

it("keeps the shape of nested lists, with or without paragraphs in the items", () => {
  const nested = (item: (text: string) => string) =>
    `<ul>${item("a")}<ul>${item("b")}</ul></ul><ol>${item("c")}</ol>`;
  const expected = ["bulleted:a", ">bulleted:b", "numbered:c"];
  expect(pasted(nested((text) => `<li>${text}</li>`))).toEqual(expected);
  expect(pasted(nested((text) => `<li><p>${text}</p></li>`))).toEqual(expected);
  expect(pasted("<ul><li>a<ul><li>b</li></ul></li></ul>")).toEqual(["bulleted:a", ">bulleted:b"]);
});

it("reads the number a list begins with", () => {
  const { doc } = paste('<ol start="4"><li>a</li><li>b</li></ol>').state;
  expect(doc.children.map(({ attrs }): unknown => attrs["start"])).toEqual([4, null]);
});

it("reads quotes of one or more paragraphs, code and rules", () => {
  expect(pasted("<blockquote>a</blockquote>")).toEqual(["quote:a"]);
  expect(pasted("<blockquote><p>a</p><p>b</p></blockquote>")).toEqual(["quote:a", "quote:b"]);
  expect(pasted("<p>a</p><hr><pre><code>b\n  c</code></pre>")).toEqual([
    "a",
    "divider:",
    "codeBlock:b\n  c",
  ]);
});

it("keeps the text of a table cell in its cell", () => {
  const { doc } = paste("<table><tr><th><p>a</p></th><td><p>b</p></td></tr></table>").state;
  expect(doc.childCount).toBe(1);
  expect(doc.firstChild?.firstChild?.children.map(({ textContent }) => textContent)).toEqual([
    "a",
    "b",
  ]);
});

it("takes nothing from HTML that a page may not hold", () => {
  const html =
    '<div data-kind="poll" data-indent="999" data-id="x" data-level="9" data-color="red">a</div>' +
    '<div data-type="image" data-width="5000" data-file-id="f"></div>' +
    '<table><tr><td colspan="100000000">b</td></tr></table>';
  const [text, image, table] = paste(html).state.doc.children;
  expect(text?.attrs).toMatchObject({ kind: "paragraph", indent: 0, level: null, color: null });
  expect(text?.attrs["id"]).not.toBe("x");
  expect(image?.attrs).toMatchObject({ fileId: "f", width: null });
  expect(table?.firstChild?.firstChild?.attrs).toMatchObject({ colspan: 1 });
});

it("brings back what was copied here", () => {
  const { editor } = openClient(seedPage([]));
  editor.commands.setContent([
    { type: "textBlock", attrs: { kind: "heading", level: 2 } },
    { type: "textBlock", attrs: { kind: "todo", checked: true, indent: 1 } },
    { type: "textBlock", attrs: { kind: "callout", icon: "💡", color: "amber" } },
    { type: "textBlock", attrs: { kind: "numbered", start: 3 } },
    { type: "image", attrs: { fileId: "f", alt: "A cat", width: 50 } },
    { type: "codeBlock", attrs: { language: "rust" }, content: [{ type: "text", text: "a\nb" }] },
  ]);
  const withoutIds = ({ state }: typeof editor) =>
    state.doc.children.map(({ type, attrs, textContent }) => [
      type.name,
      { ...attrs, id: null },
      textContent,
    ]);
  expect(withoutIds(paste(editor.getHTML()))).toEqual(withoutIds(editor));
});
