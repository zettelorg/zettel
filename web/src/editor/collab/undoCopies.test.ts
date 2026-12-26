import { TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { deleteBlocks, moveBlock, moveUp } from "../flat/moving";
import { joinForward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, linesOf, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { blockBy, typistAndMover } from "../fuzz/typist";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";
import { nothing } from "./edits";

closeClientsAfterEach();

/** Everybody has seen and stored everything. */
function settled(pair: Pair): string {
  pair.sync();
  for (const person of [pair.a, pair.b]) person.guard.allStored();
  return pair.merged();
}

/** The pages after each step. */
const after = (pair: Pair, person: Client, steps: readonly ("undo" | "redo")[]): string[] =>
  steps.map((step) => {
    person.editor.commands[step]();
    return settled(pair);
  });

const tables = ({ editor }: Client): number =>
  editor.state.doc.children.filter((node) => node.type.name === "table").length;

/** Deletes from one place to another one further down. */
function deleteAcross({ editor }: Client, from: [number, number], to: [number, number]): void {
  const lines = linesOf(editor.state.doc);
  const [start, end] = [from, to].map(([line, offset]) => (lines[line]?.start ?? 0) + offset);
  const range = TextSelection.create(editor.state.doc, start ?? 0, end);
  editor.view.dispatch(editor.state.tr.setSelection(range).deleteSelection());
}

describe("lines that say the same", () => {
  const lines = ["Title", "Notes", ">Notes", "Milk", "Eggs", "Bread", "Tea"];
  const page = lines.map((line, index) =>
    block(`b${index}`, line.replace(">", ""), line.startsWith(">") ? 1 : 0),
  );

  it("are not taken for each other when both are moved twice", () => {
    const pair = new Pair(page);
    runAt(pair.a, 0, 0, moveBlock(1, { before: 6, indent: 0 }));
    settled(pair);
    runAt(pair.b, 0, 0, moveBlock(4, { before: 7, indent: 0 }));
    settled(pair);
    for (const text of after(pair, pair.a, ["undo", "redo", "undo"])) {
      expect(text.split("Notes")).toHaveLength(3);
      expect(text.split(" | ")).toHaveLength(lines.length);
    }
  });

  it("are not taken for each other when they are cells", () => {
    const pair = new Pair([{ ...block("t", "aaaa"), table: true }, block("x", "Milk")]);
    runAt(pair.a, 4, 0, moveUp);
    settled(pair);
    // Bob empties the first cell, which Ana has written again.
    select(pair.b, 1, 0, 1);
    pair.b.editor.commands.deleteSelection();
    settled(pair);
    expect(after(pair, pair.a, ["undo", "redo"]).at(-1)).toBe(
      "Milk | tableCell: | tableCell:a | tableCell:a | tableCell:a",
    );
  });
});

describe("a block that somebody typed in after it was written again", () => {
  it("is there once after an undo and a redo", () => {
    const pair = new Pair([block("x", "Milk"), block("y", "Eggs")]);
    runAt(pair.a, 1, 0, moveUp);
    settled(pair);
    type(pair.b, 1, 4, " theirs");
    settled(pair);
    expect(after(pair, pair.a, ["undo", "redo", "undo", "redo"])).toEqual([
      "Milk | Eggs |  theirs",
      "Eggs | Milk theirs",
      "Milk | Eggs |  theirs",
      "Eggs | Milk theirs",
    ]);
  });

  it("is there once when it is code", () => {
    const pair = new Pair([block("x", "Milk"), block("y", "Eggs")]);
    runAt(pair.a, 0, 0, turnInto({ kind: "code" }));
    settled(pair);
    type(pair.b, 0, 4, " theirs");
    settled(pair);
    expect(after(pair, pair.a, ["undo", "redo"]).at(-1)).toBe("codeBlock:Milk theirs | Eggs");
  });

  it("is there once when it is a table", () => {
    const pair = new Pair([{ ...block("t", "abcd"), table: true }, block("x", "Milk")]);
    runAt(pair.a, 4, 0, moveUp);
    settled(pair);
    type(pair.b, 1, 1, "theirs");
    const moved = settled(pair);
    expect(after(pair, pair.a, ["undo", "redo"]).at(-1)).toBe(moved);
    expect(tables(pair.a)).toBe(1);
  });
});

it.each(["table", "line"])("a %s that had to stay after a redo is there once", (kind) => {
  const moved = { ...block("t", "abcd"), table: kind === "table" };
  const pair = new Pair([block("x", "one"), block("y", "two"), moved]);
  runAt(pair.a, 2, 0, moveBlock(2, { before: 0, indent: 0 }));
  settled(pair);
  // Bob's copy goes when Ana undoes, so hers is the only one for the redo to take.
  runAt(pair.b, 0, 0, deleteBlocks);
  settled(pair);
  after(pair, pair.b, ["undo"]);
  const steps = after(pair, pair.a, ["undo", "redo", "undo", "redo"]);
  const wanted = kind === "table" ? 6 : 3;
  expect(steps.map((text) => text.split(" | ").length)).toEqual([wanted, wanted, wanted, wanted]);
  expect(steps.map((text) => text.replace(/[^abcd]/g, "").length > 3)).not.toContain(false);
});

it("an undo brings back what it is to bring back, and nothing that somebody had deleted since", () => {
  const pair = new Pair([block("x", "Buy milk today"), block("y", "and some eggs")]);
  deleteAcross(pair.b, [0, 9], [1, 4]);
  stopCapturing(pair.b);
  expect(settled(pair)).toBe("Buy milk some eggs");
  select(pair.a, 0, 13, 18);
  pair.a.editor.commands.deleteSelection();
  settled(pair);
  expect(after(pair, pair.b, ["undo", "redo", "undo", "redo"])).toEqual([
    "Buy milk today | and some",
    "Buy milk some",
    "Buy milk today | and some",
    "Buy milk some",
  ]);
});

it("a redo keeps text that was on the page before its undo in a copy that somebody else made", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  for (const line of [0, 1]) runAt(pair.b, line, 0, turnInto({ kind: "code" }));
  settled(pair);
  runAt(pair.a, 0, 3, joinForward);
  settled(pair);
  // This brings the second line back, as a block that Ana wrote.
  after(pair, pair.a, ["undo"]);
  for (const text of after(pair, pair.b, ["undo", "redo", "undo", "redo"])) {
    const lines = text.replaceAll("codeBlock:", "").split(" | ");
    expect(lines.toSorted()).toEqual(["one", "two"]);
  }
});

describe("undoing a page link", () => {
  const link = ({ editor }: Client, pageId: string) =>
    editor.commands.insertContent({ type: "pageLink", attrs: { pageId } });
  const links = ({ editor }: Client) =>
    JSON.stringify(editor.getJSON()).match(/FIRST|SECOND/g) ?? [];

  it("does not double the line behind it when somebody has typed there", () => {
    const pair = new Pair([block("x", "The quick brown fox")]);
    select(pair.a, 0, 0);
    link(pair.a, "FIRST");
    stopCapturing(pair.a);
    settled(pair);
    type(pair.b, 0, 11, "red ");
    settled(pair);
    const pages = after(pair, pair.a, ["undo", "redo", "undo", "redo"]);
    expect(pages.map((text) => Array.from(text.replaceAll(" ", "")).toSorted().join(""))).toEqual(
      pages.map(() => Array.from("Thequickredbrownfox").toSorted().join("")),
    );
    expect(pages.at(-1)).toBe("The quick red brown fox");
    expect(links(pair.a)).toEqual(["FIRST"]);
  });

  it("takes that one away and not the one beside it", () => {
    const pair = new Pair([block("x", "one two"), block("y", "end")]);
    runAt(pair.b, 0, 0, moveBlock(0, { before: 2, indent: 0 }));
    for (const id of ["FIRST", "SECOND"]) {
      select(pair.a, 0, 4);
      link(pair.a, id);
      stopCapturing(pair.a);
    }
    settled(pair);
    expect(links(pair.a).toSorted()).toEqual(["FIRST", "SECOND"]);
    after(pair, pair.a, ["undo"]);
    expect(links(pair.a)).toEqual(["FIRST"]);
  });
});

describe("words behind a page link of somebody else, who takes the link away", () => {
  /** Bob puts a link behind the line, and Ana types behind that. */
  function behindLink(): Pair {
    const pair = new Pair([block("x", "one")]);
    select(pair.b, 0, 3);
    pair.b.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
    settled(pair);
    type(pair.a, 0, 4, " two");
    stopCapturing(pair.a);
    expect(settled(pair)).toBe("one two");
    return pair;
  }

  it("are undone and done again as if the link had never been there", () => {
    const pair = behindLink();
    after(pair, pair.b, ["undo"]);
    expect(after(pair, pair.a, ["undo", "redo", "undo"])).toEqual(["one", "one two", "one"]);
  });

  it("are deleted again by a redo that somebody was about to make", () => {
    const pair = behindLink();
    select(pair.a, 0, 6, 8);
    pair.a.editor.commands.deleteSelection();
    settled(pair);
    after(pair, pair.a, ["undo"]);
    after(pair, pair.b, ["undo"]);
    expect(after(pair, pair.a, ["redo", "undo"])).toEqual(["one t", "one two"]);
  });
});

it("a redo brings back what was in a text that its undo had joined with another one", () => {
  const pair = new Pair([block("x", "!")]);
  select(pair.a, 0, 0);
  const text = (words: string) => ({ type: "text", text: words });
  const lines = [text("one"), { type: "hardBreak" }, text("two"), { type: "hardBreak" }];
  pair.a.editor.commands.insertContent([...lines, text("three")]);
  stopCapturing(pair.a);
  settled(pair);
  // Bob takes the second line break away, so that he has written "three!" again.
  select(pair.b, 0, 7, 8);
  pair.b.editor.commands.deleteSelection();
  expect(settled(pair)).toBe("onetwothree!");
  expect(after(pair, pair.a, ["undo", "redo"]).at(-1)).toBe("onetwothree!");
});

it("a redo brings typed words back into a block that somebody has written again since", () => {
  const pair = new Pair([block("x", "one end")]);
  // One edit for the undo.
  runAt(pair.a, 0, 4, splitBlock);
  type(pair.a, 1, 0, "words ");
  settled(pair);
  runAt(pair.b, 0, 0, turnInto({ kind: "code" }));
  settled(pair);
  expect(after(pair, pair.a, ["undo"])).toEqual(["codeBlock:one  | end"]);
  runAt(pair.b, 1, 0, turnInto({ kind: "code" }));
  settled(pair);
  expect(after(pair, pair.a, ["redo", "undo", "redo"])).toEqual([
    "codeBlock:one  | codeBlock:endwords ",
    "codeBlock:one  | codeBlock:end",
    "codeBlock:one  | codeBlock:endwords ",
  ]);
});

it("text that has to stay after an undo keeps its block", () => {
  const pair = new Pair([block("x", "one two")]);
  runAt(pair.b, 0, 4, splitBlock);
  stopCapturing(pair.b);
  settled(pair);
  runAt(pair.a, 1, 0, moveUp);
  settled(pair);
  expect(after(pair, pair.b, ["undo", "redo", "undo", "redo"])).toEqual(
    Array.from({ length: 4 }, () => "two | one "),
  );
});

describe("edits that follow each other so closely that they are undone together", () => {
  it("go all at once, with the blocks they made", () => {
    const pair = new Pair([block("x", "one")]);
    runAt(pair.a, 0, 3, splitBlock);
    type(pair.a, 1, 0, "two");
    runAt(pair.a, 1, 3, splitBlock);
    type(pair.a, 2, 0, "three");
    expect(settled(pair)).toBe("one | two | three");
    expect(after(pair, pair.a, ["undo", "redo", "undo"])).toEqual([
      "one",
      "one | two | three",
      "one",
    ]);
  });
});

it("an undo takes away again what only the redo before it had brought back", () => {
  const pair = new Pair([block("x", "Milk"), block("y", "Eggs and bread")]);
  runAt(pair.a, 1, 0, moveUp);
  settled(pair);
  after(pair, pair.a, ["undo"]);
  select(pair.b, 0, 2, 4);
  pair.b.editor.commands.deleteSelection();
  expect(settled(pair)).toBe("Mi | Eggs and bread");
  after(pair, pair.a, ["redo"]);
  expect(after(pair, pair.a, ["undo"])).toEqual(["Mi | Eggs and bread"]);
});

it("an undo brings no line back that somebody had deleted since", () => {
  const pair = new Pair([block("x", "one"), block("y", ""), block("z", "two")]);
  for (const line of [1, 2]) {
    runAt(pair.a, line, 0, turnInto({ kind: "code" }));
    stopCapturing(pair.a);
  }
  settled(pair);
  runAt(pair.b, 2, 0, deleteBlocks);
  runAt(pair.b, 1, 0, deleteBlocks);
  expect(settled(pair)).toBe("one");
  expect(after(pair, pair.a, ["undo", "undo", "redo", "redo"])).toEqual(
    Array.from({ length: 4 }, () => "one"),
  );
});

it("undoing words that were put back takes the block with it that was made for them", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  type(pair.a, 1, 3, " words");
  runAt(pair.b, 1, 0, deleteBlocks);
  expect(settled(pair)).toBe("one |  words");
  expect(after(pair, pair.a, ["undo", "redo"])).toEqual(["one", "one |  words"]);
});

it("of a block that somebody else has turned back there is one at once after an undo", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  runAt(pair.a, 1, 0, turnInto({ kind: "code" }));
  settled(pair);
  runAt(pair.b, 1, 0, turnInto({ kind: "paragraph" }));
  settled(pair);
  pair.a.editor.commands.undo();
  // Before anybody hears of it.
  expect(outline(pair.a)).toBe("one | two");
});

it.each(["table", "line"])("an undo after a redo that had to leave a %s writes nothing", (kind) => {
  const moved = { ...block("t", "abcd"), table: kind === "table" };
  const pair = new Pair([block("x", "one"), block("y", "two"), moved]);
  runAt(pair.a, 2, 0, moveBlock(2, { before: 0, indent: 0 }));
  settled(pair);
  runAt(pair.b, 0, 0, deleteBlocks);
  settled(pair);
  after(pair, pair.b, ["undo"]);
  after(pair, pair.a, ["undo", "redo"]);
  const written = () => Y.getState(pair.a.doc.store, pair.a.doc.clientID);
  const before = written();
  after(pair, pair.a, ["undo"]);
  expect(written()).toBe(before);
});

it("text that an undo has to leave is put back although the server once had it", () => {
  const { typist: ana } = typistAndMover(moveUp);
  // The server put " words" back once, and somebody has deleted that.
  for (const update of blockBy(500, "r200-1", " words")) ana.receive([update]);
  type(ana, 1, 3, " words");
  select(ana, 2, 0, 6);
  ana.editor.commands.deleteSelection();
  expect(outline(ana)).toBe("one! | two words |  | three");
  const { doc, guard } = ana;
  doc.once("afterTransaction", (transaction) =>
    guard.afterUndo({ takes: nothing(), brings: nothing(), transaction }),
  );
  const holder = blocksOf(bodyOf(doc))[1]?.get(0);
  if (holder instanceof Y.XmlText) doc.transact(() => holder.delete(3, 6), "an undo");
  expect(outline(ana)).toBe("one! | two words |  | three");
});

it.each([
  ["an empty line", { type: "textBlock", attrs: { id: "e" } }],
  ["a rule between texts", { type: "divider", attrs: { id: "e" } }],
])("%s that was deleted comes back, and goes again", (_name, node) => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  pair.a.editor.commands.insertContentAt(5, node);
  stopCapturing(pair.a);
  settled(pair);
  const count = () => pair.b.editor.state.doc.childCount;
  expect(count()).toBe(3);
  const { doc, tr } = pair.a.editor.state;
  pair.a.editor.view.dispatch(tr.delete(5, 5 + doc.child(1).nodeSize));
  stopCapturing(pair.a);
  settled(pair);
  const counts = (["undo", "redo", "undo"] as const).map((step) => {
    pair.a.editor.commands[step]();
    settled(pair);
    return count();
  });
  expect(counts).toEqual([3, 2, 3]);
});

it("an empty line that somebody has moved is there when that is undone", () => {
  const pair = new Pair(["one", "", "two", "three"].map((text, index) => block(`b${index}`, text)));
  runAt(pair.a, 1, 0, moveBlock(1, { before: 4, indent: 0 }));
  settled(pair);
  expect(after(pair, pair.a, ["undo", "redo"])).toEqual([
    "one |  | two | three",
    "one | two | three | ",
  ]);
});
