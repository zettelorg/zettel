import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeLocks } from "@/test/locks";

import { forgetMarks, markWork, tabsWithWork } from "./work-mark";

afterEach(() => {
  vi.unstubAllGlobals();
  forgetMarks();
});

describe("the mark of a tab with unsaved work, where the browser has locks", () => {
  it("is a lock that the tab holds, and gives back when everything is saved", async () => {
    const { held } = fakeLocks();
    markWork("mine", true);
    // Asked for once, however often the tab says that it has work.
    markWork("mine", true);
    expect(held()).toEqual(["zettel-unsaved:mine"]);
    expect([...(await tabsWithWork("another"))]).toEqual(["mine"]);
    expect([...(await tabsWithWork("mine"))]).toEqual([]);
    markWork("mine", false);
    await vi.waitFor(() => expect(held()).toEqual([]));
    expect([...(await tabsWithWork("another"))]).toEqual([]);
    // And is taken again for the next unsaved words.
    markWork("mine", true);
    expect(held()).toEqual(["zettel-unsaved:mine"]);
    // Also when that is at once.
    markWork("mine", false);
    markWork("mine", true);
    // The first one is given back by now.
    await Promise.resolve();
    await Promise.resolve();
    expect(held()).toEqual(["zettel-unsaved:mine"]);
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
