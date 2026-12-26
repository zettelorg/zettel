import { describe, expect, it } from "vitest";

import { type Client, pasteHtml, pasteText, select } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

function press({ editor }: Client, key: string, modifiers: KeyboardEventInit = {}): void {
  const event = new KeyboardEvent("keydown", { key, ...modifiers });
  editor.view.someProp("handleKeyDown", (handle) => handle(editor.view, event));
}

/** The text of each cell, line breaks included, row by row. */
const cells = ({ editor }: Client): string[][] =>
  editor.state.doc.children.flatMap(({ children }) =>
    children.flatMap((row) =>
      row.type.name === "tableRow"
        ? [row.children.map((cell) => cell.textBetween(0, cell.content.size, "", "\n"))]
        : [],
    ),
  );

/** A table with "ab" in its first cell and nothing in the other three. */
function openSparse(): Client {
  const client = openBlocks([{ ...block("t", "abcd"), table: true }, block("x", "text")]);
  for (const line of [3, 2, 1, 0]) {
    select(client, line, 0, 1);
    client.editor.commands.deleteSelection();
  }
  select(client, 0, 0);
  client.editor.view.dispatch(client.editor.state.tr.insertText("ab"));
  return client;
}

describe("Enter in a table cell", () => {
  it.each([
    ["in the middle", 0, 1, 1, "a\n!b"],
    ["at the end", 0, 2, 2, "ab\n!"],
    ["instead of what is selected", 0, 0, 2, "\n!"],
    ["in an empty cell", 1, 0, 0, "\n!"],
  ])("begins a line %s", (_name, line, from, to, expected) => {
    for (const modifiers of [{}, { shiftKey: true }, { ctrlKey: true }]) {
      const client = openSparse();
      const before = cells(client);
      select(client, line, from, to);
      press(client, "Enter", modifiers);
      client.editor.view.dispatch(client.editor.state.tr.insertText("!"));
      expect(cells(client)).toEqual(
        before.map((row, at) => row.map((text, n) => (at === 0 && n === line ? expected : text))),
      );
    }
  });
});

it("no key joins or splits cells", () => {
  for (const key of ["Backspace", "Delete"]) {
    for (const modifiers of [{}, { ctrlKey: true }]) {
      for (const [line, offset] of [
        [0, 0],
        [0, 2],
        [1, 0],
        [2, 0],
        [3, 0],
      ] as const) {
        const client = openSparse();
        const before = cells(client);
        select(client, line, offset);
        press(client, key, modifiers);
        expect(cells(client)).toEqual(before);
        expect(client.editor.state.doc.childCount).toBe(2);
      }
    }
  }
});

describe("pasting blocks into a cell", () => {
  it.each([
    ["paragraphs", "<p>1</p><p>2</p>", "a1\n2b"],
    ["a list and code", "<ul><li>1</li><li>2</li></ul><pre>3\n4</pre>", "a1\n2\n3\n4b"],
    ["one word", "<b>1</b>", "a1b"],
  ])("puts lines there: %s", (_name, html, expected) => {
    const client = openSparse();
    const [first = [], ...others] = cells(client);
    select(client, 0, 1);
    pasteHtml(client, html);
    expect(cells(client)).toEqual([[expected, ...first.slice(1)], ...others]);
    expect(client.editor.state.doc.childCount).toBe(2);
  });

  it("puts lines of plain text there", () => {
    const client = openSparse();
    const [first = [], ...others] = cells(client);
    select(client, 1, 0);
    pasteText(client, "1\n2\n\n3");
    expect(cells(client)).toEqual([["ab", "1\n2\n3", ...first.slice(2)], ...others]);
  });
});

it("pastes cells of which the first one was copied empty", () => {
  const client = openBlocks([{ ...block("t", "abcd"), table: true }, block("x", "text")]);
  // From inside the last cell of a row to inside the first one of the next.
  const [first, second] = ["<tr><td></td></tr>", "<tr><td>!</td></tr>"];
  select(client, 0, 0);
  pasteHtml(client, `<table data-pm-slice="3 3 []"><tbody>${first}${second}</tbody></table>`);
  expect(cells(client)).toEqual([
    ["", "b"],
    ["!", "d"],
  ]);
});
