import { expect, it } from "vitest";

import { deleteBlocks, moveDown } from "../flat/moving";
import { indent } from "../flat/nesting";
import { splitBlock } from "../flat/text";
import { type } from "../fuzz/client";
import { closeClientsAfterEach, Pair, runAt } from "../fuzz/pair";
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
  expect(pair.merged()).toBe("t | wo | one  | three | four");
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
