import { expect, it } from "vitest";
import { deleteBlocks, moveBlock } from "../flat/moving";
import { splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { found, textOf } from "../fuzz/found";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const move = (bob: Client) => runAt(bob, 0, 0, moveBlock(0, { before: 2, indent: 0 }));

it("finds the letters on both sides of what was typed in the block at the same time", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "a longer line")]);
  const typed = (bob: Client) => {
    move(bob);
    type(bob, 1, 2, "--");
  };
  expect(found(pair, typed)).toEqual([4]);
});

it("finds the letters between two page links in code, and the links in their addresses", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "end")]);
  for (const offset of [3, 1]) {
    select(pair.a, 0, offset);
    pair.a.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
  }
  stopCapturing(pair.a);
  pair.sync();
  const code = (bob: Client) => runAt(bob, 0, 0, turnInto({ kind: "code" }));
  expect(found(pair, code)).toEqual([1, 1, 2, 1, 1]);
});

it("finds the letters in a block that was written again twice before anybody heard of it", () => {
  const pair = new Pair([block("y", "a longer line")]);
  runAt(pair.b, 0, 0, splitBlock);
  type(pair.b, 0, 0, "abcd");
  pair.sync();
  const twice = (bob: Client) => {
    runAt(bob, 0, 0, turnInto({ kind: "code" }));
    type(bob, 0, 2, "--");
    runAt(bob, 0, 0, turnInto({ kind: "paragraph" }));
  };
  expect(found(pair, twice)).toEqual([4]);
});

it("takes no half of an emoji for that of another one", () => {
  const pair = new Pair([block("x", "😀!"), block("y", "a longer line")]);
  const typed = (bob: Client) => {
    move(bob);
    select(bob, 1, 0, 3);
    // Both emoji have the same first half.
    bob.editor.view.dispatch(bob.editor.state.tr.insertText("😁"));
  };
  expect(found(pair, typed)).toEqual([0]);
  expect(outline(pair.a)).toBe("a longer line | 😁");
});

it("takes a block for no copy that somebody wrote anew with the name of one that is gone", () => {
  const pair = new Pair([block("x", "Notes and more"), block("y", "end")]);
  const text = textOf(pair);
  const again = (bob: Client) => {
    runAt(bob, 0, 0, deleteBlocks);
    pair.sync();
    const { doc, schema, tr } = bob.editor.state;
    const line = schema.node("textBlock", { id: "x", kind: "paragraph" }, [schema.text("Notes")]);
    bob.editor.view.dispatch(tr.insert(doc.content.size, line));
  };
  expect(found(pair, again, text)).toEqual([0]);
});
