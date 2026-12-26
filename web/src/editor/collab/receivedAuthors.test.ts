import { expect, it } from "vitest";
import * as Y from "yjs";
import { deleteBlocks, moveBlock } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { type Client, onLocalUpdate, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, openClient, outline, Pair, runAt } from "../fuzz/pair";
import { found, textOf } from "../fuzz/found";
import { block } from "../fuzz/seed";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";
import { isAlive, spansIn } from "./changes";

closeClientsAfterEach();

it("finds the letters that two others have written again, each without knowing of the other", () => {
  const pair = new Pair([block("w", "ab"), block("x", "cd"), block("y", "end")]);
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const own: Uint8Array[] = [];
  onLocalUpdate(third, (update) => own.push(update));
  const text = textOf(pair, 1);
  const both = (bob: Client) => {
    runAt(bob, 1, 0, joinBackward);
    pair.sync();
    runAt(third, 1, 1, splitBlock);
    pair.a.receive(own);
    expect(outline(pair.a)).toBe("abcd | d | end");
    runAt(pair.a, 0, 0, deleteBlocks);
  };
  expect(found(pair, both, text)).toEqual([1]);
});

it("does not take what one has typed for the word that another one has cut", () => {
  const pair = new Pair(["abcd", "a longer line", "end"].map((text, at) => block(`b${at}`, text)));
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const all: Uint8Array[] = [];
  for (const client of [pair.b, third]) onLocalUpdate(client, (update) => all.push(update));
  const both = (bob: Client) => {
    select(bob, 0, 0, 4);
    bob.editor.commands.deleteSelection();
    type(bob, 2, 3, "!");
    type(third, 1, 13, "abcd");
    // Both arrive as one, which the server does with what it has stored together.
    pair.a.receive(all);
  };
  expect(found(pair, both)).toEqual([0]);
});

it("does not take what one has joined to a line for what another one has typed there", () => {
  const lines = ["ab", "cd", "one", "two"].map((text, index) => block(`b${index}`, text));
  const pair = new Pair(lines);
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const own: Uint8Array[] = [];
  onLocalUpdate(third, (update) => own.push(update));
  // Bob types in the first line, and it is stored.
  type(pair.b, 0, 2, "cd");
  const typed = blocksOf(bodyOf(pair.b.doc)).flatMap((line) => spansIn(line, isAlive).slice(1, 2));
  stopCapturing(pair.b);
  const both = (bob: Client) => {
    pair.sync();
    runAt(third, 1, 0, joinBackward);
    runAt(third, 0, 0, moveBlock(0, { before: 3, indent: 0 }));
    const bobs: Uint8Array[] = [];
    onLocalUpdate(bob, (update) => bobs.push(update));
    runAt(bob, 0, 0, moveBlock(0, { before: 4, indent: 0 }));
    pair.a.receive([Y.mergeUpdates(bobs), Y.mergeUpdates(own)]);
    expect(outline(pair.a)).toBe("one | two | abcd | abcd");
    // The first one is Bob's.
    runAt(pair.a, 2, 0, deleteBlocks);
  };
  expect(found(pair, both, typed.slice(0, 1))).toEqual([0]);
});

it("leaves a line that was moved out of it when a word is cut that says the same", () => {
  const lines = ["abcd", "abcd", "one", "two"].map((text, index) => block(`b${index}`, text));
  const pair = new Pair(lines);
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const own: Uint8Array[] = [];
  onLocalUpdate(third, (update) => own.push(update));
  const text = textOf(pair, 1);
  const both = (bob: Client) => {
    // The second line is somewhere else already, of which Bob does not know.
    runAt(third, 1, 0, moveBlock(1, { before: 4, indent: 0 }));
    pair.a.receive([Y.mergeUpdates(own)]);
    runAt(bob, 0, 0, moveBlock(0, { before: 3, indent: 0 }));
    select(bob, 0, 0, 4);
    bob.editor.commands.deleteSelection();
    type(bob, 3, 3, "abcd");
    pair.sync({ asOne: true });
    const moved = blocksOf(bodyOf(pair.a.doc)).findIndex(
      ({ _item: item }) => item?.id.client === 300,
    );
    runAt(pair.a, moved, 0, deleteBlocks);
  };
  expect(found(pair, both, text)).toEqual([4]);
});

it("takes a word for the one that is nowhere else, of two that say the same", () => {
  const lines = ["abcd", "abcd", "one", "two"].map((text, index) => block(`b${index}`, text));
  const pair = new Pair(lines);
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const own: Uint8Array[] = [];
  onLocalUpdate(third, (update) => own.push(update));
  const text = textOf(pair, 1);
  const both = (bob: Client) => {
    runAt(third, 2, 0, deleteBlocks);
    runAt(third, 0, 0, moveBlock(0, { before: 3, indent: 0 }));
    pair.a.receive([Y.mergeUpdates(own)]);
    // Bob deletes both lines, and writes one of them somewhere else.
    runAt(bob, 0, 0, deleteBlocks);
    runAt(bob, 0, 0, deleteBlocks);
    type(bob, 1, 3, "abcd");
  };
  expect(found(pair, both, text)).toEqual([4]);
});
