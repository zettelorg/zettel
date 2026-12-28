import { describe, expect, it } from "vitest";

import type { BlockChange } from "@/api/types";
import { DRAWN_AT_ONCE } from "@/features/blocks";
import { added, changed, moved, removed, same } from "@/test/history";

import {
  countsOf,
  FOLD_OVER,
  foldedItems,
  KEPT_AROUND,
  linesOf,
  openedMore,
  type Item,
} from "./changes";

const many = (count: number, from = 0): BlockChange[] =>
  Array.from({ length: count }, (_, at) => same(`line ${from + at}`));

const shape = (items: readonly Item[]) =>
  items.map((item) => (item.is === "fold" ? `fold ${item.count}` : (item.line.mark ?? "same")));

const nothingOpened = new Map<number, number>();

describe("what is different in a version", () => {
  it("is counted as the server says it, and never compared again", () => {
    const changes = [
      same("a"),
      added("b"),
      added("c"),
      removed("d"),
      changed("e", "f"),
      moved("g"),
    ];
    expect(countsOf(changes)).toEqual({ added: 2, removed: 1, changed: 1, moved: 1 });
  });

  it("draws a changed block as it is in the newer text, and keeps what it said before", () => {
    const [line] = linesOf([changed("old words", "new words")]);
    expect(line?.mark).toBe("changed");
    expect(line?.block.content).toMatchObject({ text: [{ text: "new words" }] });
    expect(line?.before?.content).toMatchObject({ text: [{ text: "old words" }] });
  });

  it("numbers a list as the newer text has it: a block that is gone does not count", () => {
    const item = (change: "same" | "removed"): BlockChange => ({
      change,
      block: { id: null, indent: 0, content: { type: "numbered", start: null, text: [] } },
    });
    const lines = linesOf([item("same"), item("removed"), item("same")]);
    expect(lines.map(({ look }) => look.number)).toEqual([1, 1, 2]);
  });
});

describe("a long text", () => {
  it("folds the middle of a long run of blocks that are the same, and keeps some next to a change", () => {
    const changes = [...many(FOLD_OVER + 10), added("new"), ...many(5)];
    const items = foldedItems(linesOf(changes), nothingOpened);
    const kept = Array.from({ length: KEPT_AROUND }, () => "same");
    expect(shape(items)).toEqual([
      ...kept,
      `fold ${FOLD_OVER + 10 - 2 * KEPT_AROUND}`,
      ...kept,
      "added",
      ...Array.from({ length: 5 }, () => "same"),
    ]);
  });

  it("is not folded where nothing is different: it is all there is to read", () => {
    const items = foldedItems(linesOf(many(FOLD_OVER * 3)), nothingOpened);
    expect(items).toHaveLength(FOLD_OVER * 3);
    expect(items.every((item) => item.is === "line")).toBe(true);
  });

  it("opens a fold a part at a time, so that thousands of blocks are never drawn in one go", () => {
    const run = 3 * DRAWN_AT_ONCE;
    const lines = linesOf([added("first"), ...many(run), added("last")]);
    const folded = foldedItems(lines, nothingOpened);
    const fold = folded.find((item) => item.is === "fold");
    expect(fold).toMatchObject({ count: run - 2 * KEPT_AROUND });
    if (fold?.is !== "fold") throw new Error("nothing was folded");

    const once = openedMore(nothingOpened, fold.key);
    const after = foldedItems(lines, once);
    expect(after.filter((item) => item.is === "line")).toHaveLength(
      2 + 2 * KEPT_AROUND + DRAWN_AT_ONCE,
    );
    expect(after.find((item) => item.is === "fold")).toMatchObject({
      key: fold.key,
      count: run - 2 * KEPT_AROUND - DRAWN_AT_ONCE,
    });

    // Asked for often enough, all of it is there and the fold is gone.
    const all = [1, 2, 3].reduce((opened) => openedMore(opened, fold.key), once);
    expect(foldedItems(lines, all).every((item) => item.is === "line")).toBe(true);
    expect(foldedItems(lines, all)).toHaveLength(run + 2);
  });
});
