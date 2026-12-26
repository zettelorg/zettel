import { type EditorState, TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { moveBlock } from "../flat/moving";
import { splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, linesOf, run, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";

closeClientsAfterEach();

const FACE = "\u{1f600}";
const FAMILY = "\u{1f468}\u200d\u{1f467}";

const show = ({ doc, selection: { $from, $to } }: EditorState): string => {
  const text = $from.parent.textContent;
  expect($to.parent).toBe($from.parent);
  expect(doc.content.size).toBeGreaterThan(0);
  const [from, to] = [$from.parentOffset, $to.parentOffset];
  return `${text.slice(0, from)}^${from === to ? "" : `${text.slice(from, to)}^`}${text.slice(to)}`;
};

/** Where the selection of somebody is, in the line it is in. */
const caretOf = ({ editor }: Client): string => show(editor.state);

describe("no caret stands inside a character", () => {
  it.each([
    ["an emoji", FACE, 1],
    ["a family", FAMILY, 3],
    ["a letter with an accent", "e\u0301", 1],
  ])("%s", (_name, character, inside) => {
    const client = openBlocks([block("x", `ab${character}cd`)]);
    const end = 2 + character.length;
    select(client, 0, 0);
    select(client, 0, 2 + inside);
    expect(caretOf(client)).toBe(`ab${character}^cd`);
    // Whoever comes from behind it goes on to its front, and does not stay where they were.
    select(client, 0, end + 1);
    select(client, 0, 2 + inside);
    expect(caretOf(client)).toBe(`ab^${character}cd`);
    select(client, 0, 1, 2 + inside);
    expect(caretOf(client)).toBe(`a^b${character}^cd`);
  });

  it("also when somebody else adds the accent", () => {
    const pair = new Pair([block("x", "caf"), block("y", "end")]);
    type(pair.a, 0, 3, "e");
    pair.sync();
    type(pair.b, 0, 4, "\u0301");
    pair.sync();
    expect(caretOf(pair.a)).toBe("cafe\u0301^");
  });

  it("but the letter that somebody types next goes where they are", () => {
    // The sign that has been typed joins the letter in front of it to the one behind it.
    const client = openBlocks([block("x", "\u0915\u0937")]);
    type(client, 0, 1, "\u094d");
    client.editor.view.dispatch(client.editor.state.tr.insertText("\u0924"));
    expect(outline(client)).toBe("\u0915\u094d\u0924\u0937");
  });
});

describe("no edit writes half of a character", () => {
  it("Enter goes behind an emoji and not into it", () => {
    const pair = new Pair([block("x", `ab${FACE}cd`)]);
    select(pair.a, 0, 3);
    run(pair.a, splitBlock);
    expect(pair.merged()).toBe(`ab${FACE} | cd`);
  });

  it.each<[string, (state: EditorState) => EditorState["tr"]]>([
    ["a split", ({ tr }) => tr.split(4)],
    ["a letter", ({ tr }) => tr.insertText("x", 4)],
    ["a deletion", ({ tr }) => tr.delete(4, 6)],
    ["bold", ({ tr, schema }) => tr.addMark(1, 4, schema.mark("bold"))],
  ])("%s at a place inside one changes nothing", (_name, make) => {
    const pair = new Pair([block("x", `ab${FACE}cd`)]);
    const { state, view } = pair.a.editor;
    view.dispatch(make(state));
    expect(pair.merged()).toBe(`ab${FACE}cd`);
    expect(pair.a.editor.state.doc.firstChild?.childCount).toBe(1);
    // And the page can still be edited.
    type(pair.a, 0, 4, "!");
    expect(pair.merged()).toBe(`ab${FACE}!cd`);
  });

  it("but a line that has half of one already can be changed", () => {
    const client = openBlocks([block("x", "abcd")]);
    const text = blocksOf(bodyOf(client.doc))[0]?.get(0);
    if (text instanceof Y.XmlText) text.insert(2, "\ud83d");
    type(client, 0, 1, "!");
    expect(outline(client)).toBe("a!b\ud83dcd");
  });
});

describe("the caret after an undo", () => {
  const lines = ["top", `Milk ${FACE} and eggs`, `a longer line ${FACE} here`, "bread", "last"];

  function moved(change: (pair: Pair) => void): Client {
    const pair = new Pair(lines.map((text, index) => block(`b${index}`, text)));
    runAt(pair.a, 1, 5, moveBlock(1, { before: 4, indent: 0 }));
    stopCapturing(pair.a);
    pair.sync();
    change(pair);
    pair.sync();
    pair.a.editor.commands.undo();
    return pair.a;
  }

  const lineOf = ({ editor }: Client, text: string): number =>
    editor.state.doc.children.findIndex((node) => node.textContent.startsWith(text));

  it.each<[string, (pair: Pair) => void]>([
    ["nothing", () => undefined],
    ["types at the end of the line", ({ b }) => type(b, lineOf(b, "Milk"), 16, "!!")],
    ["turns the line into code", ({ b }) => runAt(b, 3, 0, turnInto({ kind: "code" }))],
  ])("is in the line that comes back, when somebody else %s", (_name, change) => {
    expect(caretOf(moved(change))).toBe(`Milk ^${FACE} and eggs`);
  });

  it("goes to the line that comes back also from another one, as after any undo", () => {
    const client = moved(({ a, b }) => {
      type(b, 3, 16, "!!");
      const { doc, tr } = a.editor.state;
      const place = (linesOf(doc)[4]?.start ?? 0) + 2;
      a.editor.view.dispatch(tr.setSelection(TextSelection.create(doc, place)));
    });
    expect(caretOf(client)).toBe(`Milk ^${FACE} and eggs`);
  });

  it("goes where its text is when the place is gone", () => {
    const pair = new Pair([block("x", "one"), block("y", "two words"), block("z", "three")]);
    // One entry, which began in the second line.
    type(pair.a, 1, 3, "!");
    runAt(pair.a, 2, 0, turnInto({ kind: "code" }));
    runAt(pair.a, 2, 0, moveBlock(2, { before: 0, indent: 0 }));
    stopCapturing(pair.a);
    pair.sync();
    runAt(pair.b, 2, 0, turnInto({ kind: "code" }));
    pair.sync();
    select(pair.a, 0, 4);
    expect(caretOf(pair.a)).toBe("thre^e");
    pair.a.editor.commands.undo();
    expect(outline(pair.a)).toBe("one | codeBlock:two! words | three");
    expect(caretOf(pair.a)).toBe("thre^e");
  });
});
