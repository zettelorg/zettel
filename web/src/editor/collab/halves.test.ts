import { describe, expect, it } from "vitest";

import { deleteBlocks } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { onLocalUpdate, stopCapturing, type } from "../fuzz/client";
import { cut, redo, stored, twice, undo } from "../fuzz/doubles";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const code = turnInto({ kind: "code" });

describe("two people who see a text twice each take one away at once, and one is left", () => {
  /** The server gets Bob's change first, so he hears that it is stored before he hears of Ana's. */
  function meet(pair: Pair): string {
    pair.b.guard.stored();
    pair.sync();
    pair.a.guard.stored();
    return pair.merged();
  }

  it("when both delete it", () => {
    const pair = twice();
    cut(pair.a, 1, 0, 8);
    cut(pair.b, 0, 4, 12);
    expect(meet(pair).split("and eggs")).toHaveLength(2);
    // Whoever deletes it now knows that it is the last one.
    cut(pair.b, 0, 4, 12);
    expect(pair.merged()).toBe("codeBlock:Milk | ");
  });

  it("without telling the server, which does not know that anything was lost", () => {
    const pair = twice();
    const told: unknown[] = [];
    pair.a.guard.onPutBack((putBack) => told.push(putBack));
    cut(pair.a, 0, 4, 12);
    cut(pair.b, 1, 0, 8);
    expect(meet(pair).split("and eggs")).toHaveLength(2);
    expect(told).toEqual([]);
  });

  it("but none, when one of them undoes that they had typed it", () => {
    const pair = new Pair([block("x", "Milk"), block("y", "")]);
    type(pair.a, 1, 0, "and eggs");
    stopCapturing(pair.a);
    runAt(pair.a, 1, 0, joinBackward);
    stopCapturing(pair.a);
    stored(pair);
    runAt(pair.b, 0, 0, code);
    stored(pair);
    undo(pair.a);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milkand eggs | and eggs");
    undo(pair.a);
    cut(pair.b, 0, 4, 12);
    expect(meet(pair)).toBe("codeBlock:Milk | ");
  });

  it("and not two, when the text that an undo had to leave arrives before its deletion", () => {
    const pair = new Pair([block("x", "one"), block("y", "two three")]);
    runAt(pair.a, 1, 4, splitBlock);
    stopCapturing(pair.a);
    stored(pair);
    runAt(pair.b, 1, 0, deleteBlocks);
    stored(pair);
    const updates: Uint8Array[] = [];
    onLocalUpdate(pair.a, (update) => updates.push(update));
    undo(pair.a);
    expect(updates).toHaveLength(2);
    pair.b.receive(updates.slice(1));
    pair.b.receive(updates.slice(0, 1));
    expect(pair.merged()).toBe("one | three");
  });

  it("but not what somebody deletes who has seen it, although the first one types on", () => {
    const pair = twice();
    let changes = 0;
    onLocalUpdate(pair.a, () => (changes += 1));
    cut(pair.a, 1, 0, 8);
    const deleted = changes;
    type(pair.a, 1, 0, "Bread");
    pair.sync();
    // The deletion is stored, and what was typed since is not.
    pair.a.guard.stored({ except: changes - deleted });
    cut(pair.b, 0, 4, 12);
    pair.b.guard.stored();
    expect(pair.merged()).toBe("codeBlock:Milk | Bread");
  });

  it("but not for ever, when somebody deletes that too before all is stored", () => {
    const pair = twice();
    cut(pair.a, 1, 0, 8);
    cut(pair.b, 0, 4, 12);
    pair.b.guard.stored();
    pair.sync();
    expect(outline(pair.b)).toBe("codeBlock:Milkand eggs | ");
    cut(pair.b, 0, 4, 12);
    expect(pair.merged()).toBe("codeBlock:Milk | ");
  });

  it("and not two, when the last one is lost with its line and its author puts it back", () => {
    const pair = twice();
    cut(pair.a, 1, 0, 8);
    stored(pair);
    undo(pair.a);
    cut(pair.a, 0, 4, 12);
    // Bob does not know that there is something in the line again.
    runAt(pair.b, 1, 0, deleteBlocks);
    expect(meet(pair).split("and eggs")).toHaveLength(2);
  });

  it("when one of them undoes what had left it twice", () => {
    const pair = twice();
    redo(pair.a);
    undo(pair.a);
    stored(pair);
    expect(pair.merged().split("and eggs")).toHaveLength(3);
    redo(pair.a);
    expect(outline(pair.a).split("and eggs")).toHaveLength(2);
    cut(pair.b, 0, 4, 12);
    expect(meet(pair).split("and eggs")).toHaveLength(2);
  });
});
