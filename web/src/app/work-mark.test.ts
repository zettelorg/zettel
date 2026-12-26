import { afterEach, describe, expect, it, vi } from "vitest";

import { forgetMarks, markWork, tabsWithWork } from "./work-mark";

/** The locks of a browser, as far as a mark needs them: held until the promise that was given settles. */
function fakeLocks() {
  const held = new Set<string>();
  const locks = {
    request: (name: string, act: () => Promise<void>) => {
      held.add(name);
      return act().finally(() => held.delete(name));
    },
    query: () => Promise.resolve({ held: [...held].map((name) => ({ name })) }),
  };
  vi.stubGlobal("navigator", { locks });
  return held;
}

afterEach(() => {
  vi.unstubAllGlobals();
  forgetMarks();
});

describe("the mark of a tab with unsaved work, where the browser has locks", () => {
  it("is a lock that the tab holds, and gives back when everything is saved", async () => {
    const held = fakeLocks();
    markWork("mine", true);
    // Asked for once, however often the tab says that it has work.
    markWork("mine", true);
    expect([...held]).toEqual(["zettel-unsaved:mine"]);
    expect([...(await tabsWithWork("another"))]).toEqual(["mine"]);
    expect([...(await tabsWithWork("mine"))]).toEqual([]);
    markWork("mine", false);
    await Promise.resolve();
    expect([...held]).toEqual([]);
    expect([...(await tabsWithWork("another"))]).toEqual([]);
    // And is taken again for the next unsaved words.
    markWork("mine", true);
    expect([...held]).toEqual(["zettel-unsaved:mine"]);
    markWork("mine", false);
  });

  it("leaves no note in storage", () => {
    fakeLocks();
    const written = vi.spyOn(Storage.prototype, "setItem");
    markWork("mine", true);
    markWork("mine", false);
    expect(written).not.toHaveBeenCalled();
    written.mockRestore();
  });
});

describe("the mark where the browser has no locks, as over plain HTTP", () => {
  it("is a note that every tab can read, written only when it changes", async () => {
    const written = vi.spyOn(Storage.prototype, "setItem");
    const removed = vi.spyOn(Storage.prototype, "removeItem");
    markWork("mine", true);
    markWork("mine", true);
    markWork("other", true);
    expect(written).toHaveBeenCalledTimes(2);
    expect([...(await tabsWithWork("another"))].sort()).toEqual(["mine", "other"]);
    markWork("mine", false);
    markWork("mine", false);
    markWork("other", false);
    markWork("other", false);
    expect(written).toHaveBeenCalledTimes(3);
    expect(removed).toHaveBeenCalledTimes(1);
    expect([...(await tabsWithWork("another"))]).toEqual([]);
    written.mockRestore();
    removed.mockRestore();
  });
});
