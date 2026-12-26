import { TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { deleteBlocks, moveBlock, moveDown, moveUp } from "../flat/moving";
import { indent } from "../flat/nesting";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, linesOf, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

it("undoing a split keeps the second half when somebody deleted the first", () => {
  const outcome = [["undoRescue"] as const, []].map((without) => {
    const pair = new Pair([block("x", "one two"), block("y", "three")], { without });
    runAt(pair.a, 0, 4, splitBlock);
    pair.sync();
    runAt(pair.b, 0, 0, deleteBlocks);
    pair.sync();
    pair.a.editor.commands.undo();
    return pair.merged();
  });
  expect(outcome).toEqual(["three", "two | three"]);
});

it("undoing a split keeps the second half also where somebody else edited it", () => {
  const pair = new Pair([block("x", "one two"), block("y", "three"), block("z", "four")]);
  runAt(pair.a, 0, 4, splitBlock);
  pair.sync();
  // What an undo restores is written again by whoever undoes.
  runAt(pair.b, 1, 1, splitBlock);
  pair.b.editor.commands.undo();
  runAt(pair.b, 0, 0, moveDown);
  pair.sync();
  pair.a.editor.commands.undo();
  expect(pair.merged()).toBe("two | one  | three | four");
});

it("undoing a split under a block that somebody indented meanwhile loses no text", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  runAt(pair.a, 0, 3, splitBlock);
  pair.sync();
  runAt(pair.b, 2, 0, indent);
  pair.sync();
  pair.a.editor.commands.undo();
  expect(pair.merged()).toBe("one | >two");
});

it("undoing a new block keeps what somebody else wrote in it, and gives it an id", () => {
  const pair = new Pair([block("x", "one")]);
  runAt(pair.a, 0, 3, splitBlock);
  pair.sync();
  type(pair.b, 1, 0, "theirs");
  pair.sync();
  pair.a.editor.commands.undo();
  expect(pair.merged()).toBe("one | theirs");
  for (const { editor } of [pair.a, pair.b]) {
    const ids = editor.getJSON().content.map(({ attrs }): unknown => attrs?.["id"]);
    expect(ids).toEqual(["x", expect.any(String)]);
  }
});

it("an undo and its redo leave alone what somebody else typed into restored text", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  runAt(pair.a, 1, 0, joinBackward);
  stopCapturing(pair.a);
  pair.sync();
  type(pair.b, 0, 5, "!!");
  pair.sync();
  expect(outline(pair.a)).toBe("onetw!!o");
  runAt(pair.a, 0, 0, turnInto({ kind: "code" }));
  pair.a.editor.commands.undo();
  pair.a.editor.commands.undo();
  expect(pair.merged()).toBe("one!! | two");
  pair.a.editor.commands.redo();
  expect(pair.merged().split("!!")).toHaveLength(2);
  expect(outline(pair.a).replace("!!", "")).toBe("onetwo");
});

it("puts text back in the order it was in, with its marks", () => {
  const pair = new Pair([block("x", "keep hello brave world"), block("y", "end")]);
  // The later word is typed first.
  type(pair.a, 0, 11, "very ");
  type(pair.a, 0, 5, "OH ");
  select(pair.a, 0, 14, 18);
  pair.a.editor.commands.setMark("bold");
  pair.sync();
  stopCapturing(pair.a);
  runAt(pair.a, 0, 5, splitBlock);
  pair.sync();
  runAt(pair.b, 0, 0, deleteBlocks);
  pair.sync();
  pair.a.editor.commands.undo();
  expect(pair.merged()).toBe("OH hello very brave world | end");
  expect(pair.b.editor.getHTML()).toContain("OH hello <strong>very</strong> brave world");
});

it("an undo takes text that was put back with the edit it came from, and with no other", () => {
  const pair = new Pair([block("x", "one"), block("y", "two"), block("z", "three")]);
  type(pair.b, 2, 5, "1");
  stopCapturing(pair.b);
  runAt(pair.a, 1, 0, moveUp);
  type(pair.b, 0, 3, "2");
  stopCapturing(pair.b);
  type(pair.b, 2, 6, "3");
  expect(pair.merged()).toBe("two | one2 | three13");
  const undone = [1, 2, 3].map(() => {
    pair.b.editor.commands.undo();
    return outline(pair.b);
  });
  expect(undone).toEqual(["two | one2 | three1", "two | one | three1", "two | one | three"]);
});

it("undoing a page link that was put back keeps what others typed behind it", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  runAt(pair.a, 1, 0, moveUp);
  type(pair.a, 1, 3, " theirs");
  select(pair.b, 0, 3);
  pair.b.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
  const links = () => JSON.stringify(pair.b.editor.getJSON()).split('"p1"').length - 1;
  // All at once, so that the link goes in front of what is there already.
  pair.sync({ asBatch: true });
  expect(pair.merged()).toBe("two | one theirs");
  expect(links()).toBe(1);
  pair.b.editor.commands.undo();
  expect(pair.merged()).toBe("two | one theirs");
  expect(links()).toBe(0);
});

it("undoing the last of two edits leaves what was put back of the first one", () => {
  const pair = new Pair([block("x", "one"), block("y", "two"), block("z", "end")]);
  runAt(pair.a, 1, 0, turnInto({ kind: "code" }));
  runAt(pair.b, 2, 0, joinBackward);
  stopCapturing(pair.b);
  type(pair.b, 1, 3, "1");
  type(pair.b, 1, 4, "2");
  stopCapturing(pair.b);
  type(pair.b, 1, 5, "3");
  expect(pair.merged()).toBe("one | codeBlock:two123end");
  pair.b.editor.commands.undo();
  expect(pair.merged()).toBe("one | codeBlock:two12end");
  pair.b.editor.commands.undo();
  expect(pair.merged()).toBe("one | codeBlock:twoend");
});

it("an edit that only deleted something can still be undone after others were put back", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  select(pair.b, 1, 0, 2);
  pair.b.editor.commands.deleteSelection();
  stopCapturing(pair.b);
  type(pair.b, 0, 3, "!");
  runAt(pair.a, 1, 0, moveUp);
  expect(pair.merged()).toBe("o | one!");
  pair.b.editor.commands.undo();
  pair.b.editor.commands.undo();
  expect(pair.merged()).toContain("one");
});

it("undoing a split keeps the second half when the text it was in is another one now", () => {
  const pair = new Pair([block("x", "")]);
  select(pair.a, 0, 0);
  pair.a.editor.commands.insertContent([
    { type: "pageLink", attrs: { pageId: "p1" } },
    { type: "text", text: "one two" },
  ]);
  pair.sync();
  runAt(pair.b, 0, 5, splitBlock);
  pair.sync();
  runAt(pair.a, 0, 1, splitBlock);
  expect(pair.merged()).toBe(" | one  | two");
  pair.b.editor.commands.undo();
  expect(pair.merged()).toContain("two");
});

it("undoing a join and then the split before it loses nothing that somebody else kept", () => {
  const pair = new Pair([block("x", "List"), block("y", "Buy milk, eggs"), block("z", "End")]);
  runAt(pair.b, 1, 9, splitBlock);
  stopCapturing(pair.b);
  pair.sync();
  runAt(pair.b, 2, 0, joinBackward);
  // Ana has not seen that yet.
  runAt(pair.a, 1, 0, deleteBlocks);
  pair.sync();
  pair.b.editor.commands.undo();
  pair.b.editor.commands.undo();
  expect(pair.merged()).toContain(" eggs");
});

describe("undoing the deletion of a word whose block has come and gone since", () => {
  /** Ana deletes a word and then the block, and takes that back. Then Bob deletes the block. */
  function deletedTwice({ gc }: { gc: boolean }): Pair {
    const pair = new Pair([block("x", "one"), block("y", "two words")]);
    pair.a.doc.gc ||= gc;
    select(pair.a, 1, 3, 9);
    pair.a.editor.commands.deleteSelection();
    stopCapturing(pair.a);
    type(pair.a, 1, 0, "Z");
    stopCapturing(pair.a);
    runAt(pair.a, 1, 0, deleteBlocks);
    pair.a.editor.commands.undo();
    pair.a.editor.commands.undo();
    // Now there is nothing to redo, and Yjs lets go of the block.
    type(pair.a, 0, 3, "!");
    pair.sync();
    runAt(pair.b, 1, 0, deleteBlocks);
    pair.sync();
    pair.a.editor.commands.undo();
    return pair;
  }

  it("brings the word back", () => {
    const pair = deletedTwice({ gc: false });
    pair.a.editor.commands.undo();
    expect(pair.merged()).toBe("one |  words");
    pair.a.editor.commands.redo();
    expect(pair.merged()).toBe("one");
    pair.a.editor.commands.undo();
    expect(pair.merged()).toBe("one |  words");
  });

  it("brings it back as a part of the edit, which can be done again", () => {
    const pair = new Pair([block("x", "one here"), block("y", "two words")]);
    select(pair.a, 1, 3, 9);
    pair.a.editor.commands.deleteSelection();
    // Undone together with this one.
    select(pair.a, 0, 3, 8);
    pair.a.editor.commands.deleteSelection();
    stopCapturing(pair.a);
    runAt(pair.a, 1, 0, deleteBlocks);
    pair.a.editor.commands.undo();
    type(pair.a, 0, 3, "!");
    stopCapturing(pair.a);
    pair.sync();
    runAt(pair.b, 1, 0, deleteBlocks);
    pair.sync();
    pair.a.editor.commands.undo();
    const pages = (["undo", "redo", "undo", "redo"] as const).map((step) => {
      pair.a.editor.commands[step]();
      return pair.merged();
    });
    expect(pages).toEqual(["one here |  words", "one", "one here |  words", "one"]);
  });

  it("fails in Yjs where that clears deleted blocks, but leaves the page whole and the same", () => {
    const pair = deletedTwice({ gc: true });
    expect(() => pair.a.editor.commands.undo()).toThrow(TypeError);
    type(pair.a, 0, 3, "?");
    expect(pair.merged()).toBe("one?");
    pair.a.editor.commands.undo();
    expect(pair.merged()).toBe("one");
  });
});

it("everybody sees a block in the same order that came back with a word that had come back before", () => {
  const pair = new Pair([block("x", ""), block("y", "end")]);
  type(pair.a, 0, 0, "a word");
  stopCapturing(pair.a);
  select(pair.a, 0, 2, 6);
  pair.a.editor.commands.deleteSelection();
  pair.a.editor.commands.undo();
  pair.sync();
  type(pair.b, 0, 3, "X");
  pair.sync();
  runAt(pair.a, 0, 0, deleteBlocks);
  pair.a.editor.commands.undo();
  expect(pair.merged()).toBe("a wXord | end");
});

it("a redo brings text back that was put back before the undo", () => {
  const pair = new Pair([block("x", "one"), block("y", "two"), block("z", "three four")]);
  // Bob deletes from "two" to "three", which puts " four" behind "two". Ana deletes that block.
  const { doc, tr } = pair.b.editor.state;
  const [, two, three] = linesOf(doc);
  if (!two || !three) throw new Error("There are three lines");
  const range = TextSelection.create(doc, two.start + 3, three.start + 5);
  pair.b.editor.view.dispatch(tr.setSelection(range).deleteSelection());
  stopCapturing(pair.b);
  runAt(pair.a, 1, 0, deleteBlocks);
  expect(pair.merged()).toBe("one |  four");
  pair.b.editor.commands.undo();
  expect(pair.merged()).toContain("three four");
  // Ana tidies up the empty block that this has left.
  runAt(pair.a, 1, 0, deleteBlocks);
  pair.sync();
  pair.b.editor.commands.redo();
  expect(pair.merged()).toContain(" four");
});

it("text that was put back keeps its marks when it is undone and done again", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  select(pair.b, 1, 3);
  pair.b.editor.chain().toggleBold().insertContent(" bold").run();
  runAt(pair.a, 1, 0, deleteBlocks);
  pair.sync();
  pair.b.editor.commands.undo();
  // The others remove marks that are around nothing.
  pair.sync();
  pair.b.editor.commands.redo();
  expect(pair.merged()).toBe("one |  bold");
  for (const { editor } of [pair.a, pair.b]) {
    expect(editor.getHTML()).toContain("<strong> bold</strong>");
  }
});

describe("a redo of something that somebody else has moved on since", () => {
  /** Ana changes the second block, Bob moves it down, and Ana undoes and does her change again. */
  function redone(content: object, change: (ana: Client) => void): Pair {
    const pair = new Pair([block("x", "Title"), block("y", "Milk"), block("z", "Eggs")]);
    pair.b.editor.commands.insertContentAt(7, content);
    const settle = () => {
      pair.sync();
      for (const person of [pair.a, pair.b]) person.guard.allStored();
    };
    settle();
    change(pair.a);
    settle();
    const at = pair.b.editor.state.doc.children.findIndex(({ attrs }) => attrs["indent"] === 1);
    runAt(pair.b, 0, 0, moveBlock(at, { before: at + 2, indent: 1 }));
    settle();
    pair.a.editor.commands.undo();
    settle();
    pair.a.editor.commands.redo();
    settle();
    return pair;
  }

  const text = [{ type: "text", text: "Notes" }];
  const paragraph = {
    type: "textBlock",
    attrs: { kind: "todo", checked: true, indent: 1 },
    content: text,
  };

  it("keeps the block, which Ana had turned into code", () => {
    const pair = redone(paragraph, (ana) => runAt(ana, 1, 0, turnInto({ kind: "code" })));
    expect(pair.merged()).toContain("Notes");
  });

  it.each([
    ["a line", paragraph],
    ["an image", { type: "image", attrs: { fileId: "f1", alt: "A cat", indent: 1 } }],
    [
      "a table",
      {
        type: "table",
        attrs: { indent: 1 },
        content: [{ type: "tableRow", content: [{ type: "tableCell", content: text }] }],
      },
    ],
  ])("keeps %s that Ana had moved, with all that it says", (_name, content) => {
    const down = moveBlock(1, { before: 3, indent: 1 });
    const pair = redone(content, (ana) => runAt(ana, 0, 0, down));
    const wanted = JSON.stringify(content).match(/"(?:Notes|A cat|f1|todo|tableRow)"/g) ?? [];
    const page = JSON.stringify(pair.a.editor.getJSON());
    expect(wanted.map((word) => [word, page.split(word).length - 1])).toEqual(
      wanted.map((word) => [word, 1]),
    );
    pair.merged();
  });

  it("keeps the description of an image although another copy with another one is there", () => {
    const image = { type: "image", attrs: { fileId: "f1", alt: "A cat", indent: 1 } };
    const pair = new Pair([block("x", "Title"), block("y", "Milk"), block("z", "Eggs")]);
    pair.b.editor.commands.insertContentAt(7, image);
    pair.sync();
    const images = ({ editor }: Client) =>
      editor.state.doc.children.flatMap(({ attrs }, at) => (attrs["alt"] ? [{ at, attrs }] : []));
    const moveDown = (client: Client, at: number) =>
      runAt(client, 0, 0, moveBlock(at, { before: at + 2, indent: 1 }));
    // Both move it, and Bob describes it as well: two images.
    moveDown(pair.a, 1);
    moveDown(pair.b, 1);
    const { state, view } = pair.b.editor;
    const pos = state.doc.children.slice(0, 2).reduce((sum, { nodeSize }) => sum + nodeSize, 0);
    view.dispatch(state.tr.setNodeAttribute(pos, "alt", "Tom"));
    pair.sync({ asBatch: true });
    const alts = () => images(pair.a).map(({ attrs }): unknown => attrs["alt"]);
    expect(alts().toSorted()).toEqual(["A cat", "Tom"]);
    // Bob moves Ana's on.
    const hers = images(pair.b).find(({ attrs }) => attrs["alt"] === "A cat");
    moveDown(pair.b, hers?.at ?? -1);
    pair.sync();
    for (const person of [pair.a, pair.b]) person.guard.allStored();
    pair.a.editor.commands.undo();
    pair.sync();
    for (const person of [pair.a, pair.b]) person.guard.allStored();
    pair.a.editor.commands.redo();
    pair.sync();
    expect(alts().toSorted()).toEqual(["A cat", "Tom"]);
    pair.merged();
  });
});
