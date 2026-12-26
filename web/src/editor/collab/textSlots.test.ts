import { expect, it } from "vitest";
import * as Y from "yjs";

import { splitBlock } from "../flat/text";
import { type } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { bodyOf } from "./body";
import { TEXT_HOLDERS } from "./textSlots";

closeClientsAfterEach();

/** The texts in each block, by element. */
const textsIn = (doc: Y.Doc) =>
  bodyOf(doc)
    .toArray()
    .map((child) => (child instanceof Y.XmlElement ? child.length : 0));

it("two people who start typing in the same empty block type into the same text", () => {
  const outcome = [["textSlots"] as const, []].map((without) => {
    const pair = new Pair([block("x", "one")], { without });
    runAt(pair.a, 0, 3, splitBlock);
    pair.sync();
    const slots = textsIn(pair.b.doc);
    type(pair.a, 1, 0, "aaa");
    type(pair.b, 1, 0, "bbb");
    expect(pair.merged()).toMatch(/^one \| (?:aaabbb|bbbaaa)$/);
    return slots;
  });
  expect(outcome).toEqual([
    [1, 0],
    [1, 1],
  ]);
});

/** `TextSlots` wraps a private method of y-tiptap. This fails when a release renames it. */
it("writes every new empty holder together with its text, in one update", () => {
  const { doc, editor } = openBlocks([block("x", "one")]);
  const updates: Uint8Array[] = [];
  doc.on("update", (update: Uint8Array) => updates.push(update));
  editor.commands.insertContent([
    { type: "codeBlock" },
    {
      type: "table",
      content: [{ type: "tableRow", content: [{ type: "tableHeader" }, { type: "tableCell" }] }],
    },
    { type: "textBlock" },
  ]);
  expect(updates).toHaveLength(1);
  const empty = new Map<string, number>();
  const visit = (parent: Y.XmlFragment) => {
    for (const child of parent.toArray()) {
      if (!(child instanceof Y.XmlElement)) continue;
      if (child.toArray().every((inner) => inner instanceof Y.XmlText)) {
        empty.set(child.nodeName, child.length);
      }
      visit(child);
    }
  };
  visit(bodyOf(doc));
  expect(Object.fromEntries(empty)).toEqual(
    Object.fromEntries(TEXT_HOLDERS.map((name) => [name, 1])),
  );
});
