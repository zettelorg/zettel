import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { COLLECT_MS, MAX_RESCUE_RANGES, Unsettled } from "./unsettled";

/** A document that types, and hands out each change as the editor would. */
function typist(clientId = 7) {
  const doc = new Y.Doc();
  doc.clientID = clientId;
  const made: Uint8Array[] = [];
  doc.on("update", (update: Uint8Array) => made.push(update));
  const text = doc.getText("t");
  return {
    doc,
    type: (word: string): Uint8Array => {
      text.insert(text.length, word);
      const update = made.at(-1);
      if (update === undefined) throw new Error("nothing was typed");
      return update;
    },
  };
}

/** What a second document reads once it has been given `updates`. */
function readBy(updates: readonly Uint8Array[]): string {
  const other = new Y.Doc();
  for (const update of updates) Y.applyUpdate(other, update);
  return other.getText("t").toJSON();
}

/** A list with `count` updates sent, numbered 1 to `count`. */
function sent(count: number) {
  const { type } = typist();
  const list = new Unsettled();
  for (let n = 0; n < count; n += 1) {
    list.edit(type(`w${n};`), n * 1000);
    list.seal(n * 1000);
  }
  return { list, out: list.take() };
}

describe("collecting", () => {
  it("says how many changes are not stored, however few updates they go in", () => {
    const { type } = typist();
    const list = new Unsettled();
    for (const [at, word] of ["a", "b", "c"].entries()) list.edit(type(word), at);
    list.seal(3);
    list.edit(type("d"), 4);
    list.seal(100);
    list.edit(type("e"), 101);
    expect(list.take()).toHaveLength(2);
    expect(list.changes).toBe(5);
    list.received(1);
    expect(list.changes).toBe(2);
    list.received(2);
    expect(list.changes).toBe(1);
  });

  it("lets the first change after a pause go at once", () => {
    const { type } = typist();
    const list = new Unsettled();
    expect(list.dueAt).toBeNull();
    list.edit(type("a"), 500);
    expect(list.dueAt).toBe(500);
  });

  it("merges what is typed within 40 ms of the last one that went", () => {
    const { type } = typist();
    const list = new Unsettled();
    list.edit(type("a"), 0);
    list.seal(0);
    list.edit(type("b"), 10);
    list.edit(type("c"), 20);
    expect(list.dueAt).toBe(COLLECT_MS);
    list.seal(COLLECT_MS);
    const out = list.take();
    expect(out).toHaveLength(2);
    expect(readBy(out.map(({ update }) => update))).toBe("abc");
    // After a pause, the next one goes at once again.
    list.edit(type("d"), 500);
    expect(list.dueAt).toBe(500);
  });

  it("keeps the merged update as its author made it: no state of the document is encoded", () => {
    const { type, doc } = typist();
    const others = new Y.Doc();
    others.clientID = 99;
    others.getText("t").insert(0, "theirs ");
    Y.applyUpdate(doc, Y.encodeStateAsUpdate(others));
    const list = new Unsettled();
    list.edit(type("x"), 0);
    list.edit(type("y"), 1);
    list.seal(1);
    const [only] = list.take();
    const clients = new Set(
      Y.decodeUpdate(only?.update ?? new Uint8Array()).structs.map((s) => s.id.client),
    );
    expect([...clients]).toEqual([7]);
  });

  it("sends a long time's typing in parts that the server takes", () => {
    const { type } = typist();
    const list = new Unsettled();
    const page = "x".repeat(700_000);
    list.edit(type(page), 0);
    list.edit(type(page), 1);
    list.edit(type("end"), 2);
    list.seal(2);
    const out = list.take();
    expect(out).toHaveLength(2);
    expect(readBy(out.map(({ update }) => update))).toHaveLength(1_400_003);
  });

  it("counts a change that waits for the end of a word as unsent", () => {
    const { type } = typist();
    const list = new Unsettled();
    expect(list.isEmpty).toBe(true);
    list.edit(type("a"), 3);
    expect(list.isEmpty).toBe(false);
    expect(list.since).toBe(3);
    expect(list.take()).toEqual([]);
  });
});

describe("numbers", () => {
  it("begin at one and go up by one", () => {
    const { list, out } = sent(3);
    expect(out.map(({ number }) => number)).toEqual([1, 2, 3]);
    // Nothing is handed out a second time on the same socket.
    expect(list.take()).toEqual([]);
  });

  it("are confirmed from the front", () => {
    const { list } = sent(3);
    list.received(2);
    expect(list.updates().length).toBe(1);
    list.received(2);
    expect(list.updates().length).toBe(1);
    list.received(3);
    expect(list.isEmpty).toBe(true);
  });

  it("start again on a new socket, and nothing is counted twice", () => {
    const { list } = sent(4);
    list.received(1);
    list.rejoin();
    const again = list.take();
    expect(again.map(({ number }) => number)).toEqual([1, 2, 3]);
    list.received(1);
    expect(list.updates().length).toBe(2);
    list.received(1);
    expect(list.updates().length).toBe(2);
  });

  it("keep what was typed in the order it was typed, over any number of sockets", () => {
    const { type } = typist();
    const list = new Unsettled();
    const all: Uint8Array[] = [];
    for (let n = 0; n < 6; n += 1) {
      list.edit(type(`w${n};`), n * 1000);
      list.seal(n * 1000);
      all.push(...list.take().map(({ update }) => update));
      if (n % 2 === 1) {
        list.rejoin();
        all.push(...list.take().map(({ update }) => update));
      }
    }
    expect(readBy(all)).toBe("w0;w1;w2;w3;w4;w5;");
  });
});

describe("a refusal", () => {
  it("leaves the ones before it to be confirmed", () => {
    const { list } = sent(4);
    list.refused(3);
    list.received(2);
    expect(list.updates().length).toBe(2);
  });

  it("keeps everything from it on, whatever is confirmed later", () => {
    const { list } = sent(4);
    list.refused(3);
    list.received(4);
    expect(list.updates().length).toBe(2);
    expect(list.isFrozen).toBe(true);
  });

  it("sends nothing more on that socket, and all of it on the next", () => {
    const { type } = typist();
    const list = new Unsettled();
    list.edit(type("a"), 0);
    list.seal(0);
    list.take();
    list.refused(1);
    list.edit(type("b"), 1000);
    list.seal(1000);
    expect(list.take()).toEqual([]);
    expect(list.updates().length).toBe(2);
    list.rejoin();
    expect(list.isFrozen).toBe(false);
    const out = list.take();
    expect(out.map(({ number }) => number)).toEqual([1, 2]);
    expect(readBy(out.map(({ update }) => update))).toBe("ab");
  });
});

describe("text that was put back", () => {
  it("is named in front of the update that brings it, and again on the next socket", () => {
    const { type } = typist();
    const list = new Unsettled();
    list.putBack([[4, 2]]);
    list.edit(type("ab"), 0);
    list.seal(0);
    expect(list.take().map(({ rescue }) => rescue)).toEqual([[[4, 2]]]);
    list.rejoin();
    expect(list.take().map(({ rescue }) => rescue)).toEqual([[[4, 2]]]);
  });

  it("is one list for updates that are merged, in the order given", () => {
    const { type } = typist();
    const list = new Unsettled();
    list.edit(type("a"), 0);
    list.seal(0);
    list.putBack([[9, 1]]);
    list.edit(type("b"), 5);
    list.putBack([
      [2, 3],
      [20, 0],
    ]);
    list.edit(type("c"), 6);
    list.seal(COLLECT_MS);
    const [, merged] = list.take();
    // A range of nothing is not one.
    expect(merged?.rescue).toEqual([
      [9, 1],
      [2, 3],
    ]);
  });

  it("stays in the pieces the guard named: ranges whose clocks follow each other are not joined", () => {
    const { type } = typist();
    const list = new Unsettled();
    // Typed at two places, one after the other. As one range the server could add the text twice.
    list.putBack([
      [4, 2],
      [6, 3],
    ]);
    list.edit(type("ab"), 0);
    list.putBack([[9, 1]]);
    list.edit(type("c"), 1);
    list.seal(1);
    expect(list.take().map(({ rescue }) => rescue)).toEqual([
      [
        [4, 2],
        [6, 3],
        [9, 1],
      ],
    ]);
  });

  it("never names more ranges than a frame may hold", () => {
    const { type } = typist();
    const list = new Unsettled();
    const many = Array.from({ length: MAX_RESCUE_RANGES }, (_, n): [number, number] => [n * 2, 1]);
    list.putBack(many);
    list.edit(type("a"), 0);
    list.putBack([[5000, 1]]);
    list.edit(type("b"), 1);
    list.seal(1);
    const out = list.take();
    expect(out.map(({ rescue }) => rescue.length)).toEqual([MAX_RESCUE_RANGES, 1]);
    expect(readBy(out.map(({ update }) => update))).toBe("ab");
  });
});

describe("what is unsent", () => {
  it("begins at the first clock of the oldest change, sealed or not", () => {
    const { type } = typist();
    const list = new Unsettled();
    expect(list.firstClock(7)).toBeNull();
    list.edit(type("abc"), 0);
    list.seal(0);
    list.take();
    list.received(1);
    list.edit(type("de"), 100);
    expect(list.firstClock(7)).toBe(3);
    list.seal(100);
    list.edit(type("f"), 110);
    expect(list.firstClock(7)).toBe(3);
    expect(list.updates()).toHaveLength(2);
  });

  it("is forgotten only when the list is emptied on purpose", () => {
    const { list } = sent(2);
    list.clear();
    expect(list.isEmpty).toBe(true);
    expect(list.take()).toEqual([]);
  });
});

describe("what a catch-up shows to be stored", () => {
  it("is taken off the list: an entry of the log that is one of ours, byte for byte", () => {
    const { list, out } = sent(3);
    list.rejoin();
    const [, second] = out;
    list.dropStored([Uint8Array.of(1, 2, 3), second?.update ?? new Uint8Array()]);
    const again = list.take();
    expect(again).toHaveLength(2);
    expect(again.map(({ update }) => update)).not.toContain(second?.update);
  });

  it("is taken off the list when the server has the clocks of an update that only adds", () => {
    const { type, doc } = typist();
    const list = new Unsettled();
    list.edit(type("abc"), 0);
    list.seal(0);
    list.edit(type("de"), 1000);
    list.seal(1000);
    // The server has the first three letters of this client, and not the next two.
    list.dropCovered(new Map([[doc.clientID, 3]]));
    expect(list.updates()).toHaveLength(1);
    expect(list.firstClock(doc.clientID)).toBe(3);
  });

  it("keeps an update that deletes, whatever the clocks say: no clock tells whether that arrived", () => {
    const { type, doc } = typist();
    const list = new Unsettled();
    list.edit(type("abc"), 0);
    list.seal(0);
    const made: Uint8Array[] = [];
    doc.on("update", (update: Uint8Array) => made.push(update));
    doc.getText("t").delete(0, 1);
    list.edit(made.at(-1) ?? new Uint8Array(), 1000);
    list.seal(1000);
    list.dropCovered(new Map([[doc.clientID, 99]]));
    expect(list.updates()).toHaveLength(1);
  });

  it("keeps an update that adds and deletes at once, though the server has all that it adds", () => {
    const { type, doc } = typist();
    const list = new Unsettled();
    list.edit(type("abc"), 0);
    list.seal(0);
    const made: Uint8Array[] = [];
    doc.on("update", (update: Uint8Array) => made.push(update));
    // A letter typed over another one: both in one change.
    doc.transact(() => {
      doc.getText("t").delete(0, 1);
      doc.getText("t").insert(0, "x");
    });
    list.edit(made.at(-1) ?? new Uint8Array(), 1000);
    list.seal(1000);
    list.dropCovered(new Map([[doc.clientID, 99]]));
    expect(list.updates()).toHaveLength(1);
    expect(list.firstClock(doc.clientID)).toBe(3);
  });
});
