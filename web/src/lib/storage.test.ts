import { describe, expect, it, vi } from "vitest";

import { eraseStored, readStored, writeStored } from "./storage";

describe("storage", () => {
  it("keeps a value under the app's prefix, and forgets it", () => {
    writeStored("last", "family");
    expect(readStored("last")).toBe("family");
    expect(window.localStorage.getItem("zettel:last")).toBe("family");
    writeStored("last", null);
    expect(readStored("last")).toBeNull();
  });

  it("erases what is under the prefix and nothing else", () => {
    writeStored("a", "1");
    writeStored("b", "2");
    window.sessionStorage.setItem("zettel:draft", "3");
    window.localStorage.setItem("zettel.theme", "dark");

    eraseStored();

    expect(Object.keys(window.localStorage)).toEqual(["zettel.theme"]);
    expect(window.sessionStorage).toHaveLength(0);
  });

  it("works as if empty when the browser blocks storage", () => {
    vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
      throw new DOMException("blocked", "SecurityError");
    });
    writeStored("last", "family");
    expect(readStored("last")).toBeNull();
    eraseStored();
    vi.restoreAllMocks();
  });
});
