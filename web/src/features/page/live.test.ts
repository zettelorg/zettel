import { describe, expect, it } from "vitest";

import type { SaveState, StopReason } from "@/editor";

import { saveWords } from "./live";

const unsent = { text: "words", others: 0 };

describe("what the top bar says about the changes on a page", () => {
  it("is nothing while the text is not there", () => {
    expect(saveWords({ is: "opening" })).toBeNull();
  });

  it.each([
    [{ is: "saved" }, "Saved"],
    [{ is: "saving" }, "Saving…"],
    [{ is: "unsaved", since: 0, why: "offline" }, "Not saved yet: no connection"],
    [{ is: "unsaved", since: 0, why: "storage" }, "Not saved yet: the server cannot store changes"],
    [{ is: "unsaved", since: 0, why: "slow" }, "Not saved yet"],
    [{ is: "stopped", why: "refused", unsent }, "These edits were not saved"],
    [{ is: "stopped", why: "invalid", unsent }, "These edits were not saved"],
    [{ is: "signed_out" }, "You are signed out"],
  ] as const satisfies readonly (readonly [SaveState, string])[])("%o: %s", (state, full) => {
    expect(saveWords(state)?.full).toBe(full);
  });

  it("is quiet only for what is saved or on its way", () => {
    const tone = (state: SaveState) => saveWords(state)?.tone;
    expect(tone({ is: "saved" })).toBe("quiet");
    expect(tone({ is: "saving" })).toBe("quiet");
    expect(tone({ is: "unsaved", since: 0, why: "slow" })).toBe("warn");
    expect(tone({ is: "stopped", why: "refused", unsent })).toBe("danger");
  });

  it("never says Saved for a page that has stopped", () => {
    const reasons: (StopReason | "refused")[] = [
      "invalid",
      "update_too_large",
      "document_full",
      "too_large",
      "forbidden",
      "gone",
      "unreadable",
      "other_schema",
      "refused",
    ];
    for (const why of reasons) {
      // With everything stored, the page says why above its text, and the top bar says nothing.
      expect(saveWords({ is: "stopped", why, unsent: null })).toBeNull();
      expect(saveWords({ is: "stopped", why, unsent })?.full).toBe("These edits were not saved");
    }
  });

  it("has a short form for a narrow screen: the sign alone while all is well, words for trouble", () => {
    expect(saveWords({ is: "saved" })?.short).toBeNull();
    expect(saveWords({ is: "saving" })?.short).toBeNull();
    expect(saveWords({ is: "unsaved", since: 0, why: "offline" })?.short).toBe("Not saved yet");
    expect(saveWords({ is: "stopped", why: "refused", unsent })?.short).toBe("Not saved");
  });

  it("says that the person is signed out, and not that the connection is gone", () => {
    expect(saveWords({ is: "signed_out" })).toMatchObject({
      full: "You are signed out",
      tone: "warn",
    });
  });
});
