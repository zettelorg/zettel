import { describe, expect, it } from "vitest";

import { allParts, beginningOf, findInParts, itemsOf, joined, nextPart, type Part } from "./list";

/** A list in three parts, each of which names the last of its items. It keeps what it was asked for. */
function inThree() {
  const parts = new Map<number | null, Part<number, number>>([
    [null, { items: [1, 2], next: 2 }],
    [2, { items: [3], next: 3 }],
    [3, { items: [4, 5], next: null }],
  ]);
  const asked: (number | null)[] = [];
  const ask = (after: number | null) => {
    asked.push(after);
    const part = parts.get(after);
    return part === undefined ? Promise.reject(new Error("no such part")) : Promise.resolve(part);
  };
  return { asked, ask };
}

describe("a list of the server", () => {
  it("that is always whole is its items", async () => {
    expect(await itemsOf(Promise.resolve({ items: ["a", "b"], next: null }))).toEqual(["a", "b"]);
  });

  it("gives its beginning to whoever needs no more, and is asked once", async () => {
    const { asked, ask } = inThree();
    expect(await beginningOf(ask(null))).toEqual([1, 2]);
    expect(asked).toEqual([null]);
  });

  it("is read to its end, each part after the one before", async () => {
    const { asked, ask } = inThree();
    expect(await allParts(ask)).toEqual([1, 2, 3, 4, 5]);
    expect(asked).toEqual([null, 2, 3]);
  });

  it("is searched only as far as it takes", async () => {
    const { asked, ask } = inThree();
    expect(await findInParts(ask, (item) => item === 3)).toBe(3);
    expect(asked).toEqual([null, 2]);
    expect(await findInParts(ask, (item) => item === 9)).toBeUndefined();
  });

  it("fails as a whole when one part cannot be read", async () => {
    const broken = (after: number | null) =>
      after === null ? inThree().ask(null) : Promise.reject(new Error("lost"));
    await expect(allParts(broken)).rejects.toThrow("lost");
  });

  it("goes on for a screen where the last part says, and is one list there", () => {
    const pages = [
      { items: [1, 2], next: 2 },
      { items: [3], next: null },
    ];
    expect(pages.map(nextPart)).toEqual([2, null]);
    expect(joined({ pages })).toEqual([1, 2, 3]);
  });
});
