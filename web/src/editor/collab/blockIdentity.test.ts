import { expect, it } from "vitest";
import * as Y from "yjs";

import { moveBlock, moveUp } from "../flat/moving";
import { run, type } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { bodyOf } from "./body";

closeClientsAfterEach();

const blocks = [block("x", "one"), block("y", "two")];

it("what is typed into a block that somebody moves stays in it, on a page of two blocks too", () => {
  // The guard puts it into its block in either case, so it is left out.
  const outcome = [["mergeGuard", "blockIdentity"] as const, ["mergeGuard"] as const].map(
    (without) => {
      const pair = new Pair(blocks, { without });
      runAt(pair.a, 1, 0, moveUp);
      type(pair.b, 1, 3, "!");
      return pair.merged();
    },
  );
  expect(outcome).toEqual(["two | one!", "two! | one"]);
});

it("a block that moves over many others is the only one that is written again", () => {
  const many = Array.from({ length: 9 }, (_, index) => block(`b${index}`, `${index}`));
  for (const [from, before] of [
    [0, 9],
    [8, 0],
    [2, 6],
  ] as const) {
    const client = openBlocks(many);
    const stored = new Set(bodyOf(client.doc).toArray());
    expect(run(client, moveBlock(from, { before, indent: 0 }))).toBe(true);
    const written = bodyOf(client.doc)
      .toArray()
      .filter((child) => !stored.has(child));
    expect(
      written.map((child) => child instanceof Y.XmlElement && child.getAttribute("id")),
    ).toEqual([`b${from}`]);
  }
});
