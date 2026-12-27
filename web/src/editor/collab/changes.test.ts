import { expect, it } from "vitest";
import * as Y from "yjs";

import { addedItems, contentOf } from "./changes";

it("what a repair adds in the middle of a change does not belong to that", () => {
  const doc = new Y.Doc();
  const text = doc.getText("t");
  const added: number[] = [];
  doc.once("beforeObserverCalls", () => {
    doc.transact(() => text.insert(0, "repair"));
  });
  doc.once("afterTransaction", (transaction) => {
    added.push(...contentOf(addedItems(transaction)).map(({ len }) => len));
  });
  text.insert(0, "abc");
  expect(text.length).toBe(9);
  expect(added).toEqual([3]);
});
