import { expect, it } from "vitest";

import { copyId, madeId, originalId, readId, rescuedBy, rescueName } from "./ids";

/** The largest numbers that Yjs counts with. */
const LATE = { client: Number.MAX_SAFE_INTEGER, clock: Number.MAX_SAFE_INTEGER };

it("reads an id by the rule of the server, and nothing else as one", () => {
  for (const id of ["b1", "A.b_c-9", "0", "x".repeat(200)]) expect(readId(id)).toBe(id);
  const none = ["", "a page/block/hash z", "a/b", "ä", "a\n", " a", "x".repeat(201), null, 7, {}];
  for (const raw of none) expect(readId(raw)).toBeNull();
});

it("names a copy after the block it is a copy of", () => {
  expect(copyId(madeId("b1"), { client: 4, clock: 9 })).toBe("b1.4-9");
  expect(originalId(madeId("b1.4-9"))).toBe("b1");
  expect(originalId(madeId("b1"))).toBe("b1");
  // A block whose id begins with what parts a copy from its block is a copy of nothing.
  expect(originalId(madeId(".4-9"))).toBe(".4-9");
});

it("makes no id of a text that is none", () => {
  expect(() => madeId("a b")).toThrow();
});

it("gives a copy an id, however long the id it comes from", () => {
  for (const length of [1, 150, 166, 167, 199, 200]) {
    const id = madeId("x".repeat(length));
    const copy = copyId(id, LATE);
    expect(readId(copy), `a copy of ${length} characters`).toBe(copy);
    expect(copy).not.toBe(id);
    expect(originalId(copy)).toBe(id.slice(0, originalId(copy).length));
  }
});

it("gives a copy of a copy an id for ever, and never the one it had", () => {
  let id = madeId("x".repeat(180));
  const seen = new Set([id]);
  for (let turn = 0; turn < 50; turn++) {
    // The same block is the copy every time, as when it loses against an older one again and again.
    const copy = copyId(id, LATE);
    expect(readId(copy)).toBe(copy);
    expect(copy).not.toBe(id);
    expect(originalId(copy).startsWith("x")).toBe(true);
    seen.add(copy);
    id = copy;
  }
  expect(seen.size).toBeGreaterThan(2);
});

it("names a block for lost text by who wrote it", () => {
  const name = rescueName({ client: 12, clock: 40 });
  expect(readId(name)).toBe(name);
  expect(rescuedBy(name)).toEqual({ client: 12, clock: 40 });
  expect(rescuedBy(madeId("b1"))).toBeNull();
  expect(rescuedBy(null)).toBeNull();
});
