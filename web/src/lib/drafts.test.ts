import { afterEach, describe, expect, it, vi } from "vitest";

import { draftsOf, dropDraft, hasDraft, keepDraft, keptDraft, partOf, whenUnkept } from "./drafts";
import { runErasers } from "./erasers";
import { eraseStored, readStored, writeStored } from "./storage";

afterEach(() => vi.restoreAllMocks());

describe("a draft", () => {
  it("is there again as it was kept, until it is dropped", () => {
    expect(keptDraft("title-draft:1")).toBeNull();
    keepDraft("title-draft:1", { title: "Plan B" });
    expect(keptDraft("title-draft:1")).toEqual({ title: "Plan B" });
    expect(hasDraft("title-draft:2")).toBe(false);
    dropDraft("title-draft:1");
    expect(hasDraft("title-draft:1")).toBe(false);
  });

  it("is nothing when something else wrote it", () => {
    writeStored("form-draft:x", "{");
    expect(keptDraft("form-draft:x")).toBeNull();
  });

  it("is erased with everything else of the person", () => {
    keepDraft("comment-draft:page:1", { type: "doc" });
    keepDraft("text-draft:1", { text: "Milk" });
    eraseStored();
    expect(hasDraft("comment-draft:page:1")).toBe(false);
    expect(hasDraft("text-draft:1")).toBe(false);
  });

  it("is of its tab alone when it is the text of a page", () => {
    keepDraft("text-draft:1", { text: "Milk" });
    expect(readStored("text-draft:1")).toBeNull();
    expect(readStored("text-draft:1", "sessionStorage")).not.toBeNull();
  });

  it("is kept as long as the app is open where the browser keeps nothing", async () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });
    keepDraft("form-draft:x", { name: "Design" });
    expect(keptDraft("form-draft:x")).toEqual({ name: "Design" });
    expect(draftsOf("form-draft")).toEqual(["x"]);
    await runErasers();
    expect(hasDraft("form-draft:x")).toBe(false);
  });

  it("says once that the browser keeps nothing, and again only after it kept something", async () => {
    const say = vi.fn();
    whenUnkept(say);
    const full = () =>
      vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
        throw new DOMException("full", "QuotaExceededError");
      });
    expect(keepDraft("form-draft:x", { name: "D" })).toBe("in_browser");
    full();
    expect(keepDraft("form-draft:x", { name: "De" })).toBe("in_tab");
    keepDraft("form-draft:x", { name: "Des" });
    expect(say).toHaveBeenCalledTimes(1);
    vi.restoreAllMocks();
    keepDraft("form-draft:x", { name: "Desi" });
    full();
    keepDraft("form-draft:x", { name: "Desig" });
    expect(say).toHaveBeenCalledTimes(2);
    whenUnkept(() => undefined);
    await runErasers();
  });

  it("is listed with those of its kind", () => {
    keepDraft("text-draft:1", { text: "Milk" });
    keepDraft("text-draft:2", { text: "Bread" });
    keepDraft("title-draft:3", { title: "Plan" });
    expect(draftsOf("text-draft").toSorted()).toEqual(["1", "2"]);
  });
});

it("reads a part of whatever was kept", () => {
  expect(partOf({ a: 1 }, "a")).toBe(1);
  for (const kept of [null, "a", 7, {}]) expect(partOf(kept, "a")).toBeUndefined();
});
