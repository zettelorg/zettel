import { afterEach, describe, expect, it, vi } from "vitest";

import { copyText } from "./clipboard";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("copying text", () => {
  it("puts it on the clipboard and says that it did", async () => {
    const writeText = vi.fn<(text: string) => Promise<void>>().mockResolvedValue();
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    await expect(copyText("two lines\nof text")).resolves.toBe(true);
    expect(writeText).toHaveBeenCalledWith("two lines\nof text");
  });

  it("says that it could not, where the browser refuses", async () => {
    const writeText = vi.fn<(text: string) => Promise<void>>().mockRejectedValue(new Error("no"));
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    await expect(copyText("text")).resolves.toBe(false);
  });

  it("says that it could not, where there is no clipboard at all: a page without HTTPS", async () => {
    vi.stubGlobal("navigator", {});
    await expect(copyText("text")).resolves.toBe(false);
  });
});
