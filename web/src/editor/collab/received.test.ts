import { expect, it } from "vitest";

import { moveBlock } from "../flat/moving";
import { splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";
import { isAlive, spansIn } from "./changes";
import { Lineage } from "./lineage";
import { Received } from "./received";
import { spansOf } from "./spans";

closeClientsAfterEach();

/** What of the text that was in the first block Ana finds in Bob's copy of it, by its length. */
function found(pair: Pair, change: (bob: Client) => void): number[] {
  const body = bodyOf(pair.a.doc);
  const lineage = new Lineage(body);
  const received = new Received(body, lineage);
  pair.a.doc.on("afterTransaction", (transaction) => received.observe(transaction));
  const [first] = blocksOf(body);
  const before = first ? spansIn(first, isAlive) : [];
  change(pair.b);
  pair.sync({ asBatch: true });
  return before.map((span) =>
    spansOf(lineage.aliveOf(span).toDeleteSet()).reduce((sum, { len }) => sum + len, 0),
  );
}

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
    runAt(bob, 0, 0, turnInto({ kind: "paragraph" }));
  };
  expect(found(pair, twice)).toEqual([4]);
});
