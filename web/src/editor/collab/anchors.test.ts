import { expect, it } from "vitest";
import * as Y from "yjs";

import { straightenAnchors } from "./anchors";

const SOMEBODY_ELSE = "somebody else";

const texts = (doc: Y.Doc): string[] =>
  doc
    .getArray<Y.Text>("blocks")
    .toArray()
    .map((text) => text.toJSON());

/**
 * Ana deletes a word and undoes that, somebody types in the middle of it, and Ana deletes the block and
 * undoes that too. Returns what she sees and what the others see.
 */
function afterTwoUndos(straighten: (transaction: Y.Transaction) => void): [string[], string[]] {
  const [ana, other] = [new Y.Doc(), new Y.Doc()];
  ana.clientID = 1;
  other.clientID = 2;
  const manager = new Y.UndoManager(ana.getArray("blocks"), { captureTimeout: 0 });
  ana.on("update", (update: Uint8Array) => Y.applyUpdate(other, update));
  ana.on("afterTransaction", (transaction: Y.Transaction) => {
    if (transaction.origin === manager) straighten(transaction);
  });
  const block = new Y.Text();
  ana.getArray("blocks").insert(0, [block]);
  block.insert(0, "a word");
  block.delete(2, 4);
  manager.undo();
  other.getArray<Y.Text>("blocks").get(0).insert(3, "X");
  Y.applyUpdate(ana, Y.encodeStateAsUpdate(other), SOMEBODY_ELSE);
  ana.getArray("blocks").delete(0, 1);
  manager.undo();
  return [texts(ana), texts(other)];
}

it("everybody sees restored text in the same order", () => {
  const [mine, theirs] = afterTwoUndos(straightenAnchors);
  expect(mine).toEqual(["a wXord"]);
  expect(theirs).toEqual(mine);
});

it("Yjs alone puts it somewhere else for others", () => {
  // When this fails, Yjs has solved it, and `straightenAnchors` can go.
  const [mine, theirs] = afterTwoUndos(() => undefined);
  expect(theirs).not.toEqual(mine);
});
