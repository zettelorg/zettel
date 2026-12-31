import { describe, expect, it } from "vitest";

import type { SaveState, StopReason } from "@/editor";

import { saveWords } from "./live";

const unsent = { text: "words", others: 0 };

describe("what the top bar says about the changes on a page", () => {
  it("is nothing while the text is not there", () => {
    expect(saveWords({ is: "opening" }, true)).toBeNull();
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
    [{ is: "unsaved", since: 0, why: "room" }, "Not saved yet: too many pages open"],
    [{ is: "cut_off", why: "offline" }, "No connection: you may not see what others write"],
    [{ is: "cut_off", why: "room" }, "Waiting: too many pages open"],
  ] as const satisfies readonly (readonly [SaveState, string])[])("%o: %s", (state, full) => {
    expect(saveWords(state, true)?.full).toBe(full);
  });

  it("is nothing of what is saved to whoever may only read the page", () => {
    expect(saveWords({ is: "saved" }, false)).toBeNull();
    // What they typed before the right to it went is still theirs, and so is a page that stands still.
    const typed = saveWords({ is: "stopped", why: "refused", unsent }, false);
    expect(typed?.full).toBe("These edits were not saved");
    const apart = saveWords({ is: "cut_off", why: "offline" }, false);
    expect(apart?.full).toBe("No connection: you may not see what others write");
  });

  it("is quiet only for what is saved or on its way", () => {
    const tone = (state: SaveState) => saveWords(state, true)?.tone;
    expect(tone({ is: "saved" })).toBe("quiet");
    expect(tone({ is: "saving" })).toBe("quiet");
    expect(tone({ is: "unsaved", since: 0, why: "slow" })).toBe("warn");
    expect(tone({ is: "stopped", why: "refused", unsent })).toBe("danger");
    // No alarm: nothing of the person's is at risk. But it is said, which `quiet` never is.
    expect(tone({ is: "cut_off", why: "offline" })).toBe("note");
    // Here the person has something to do.
    expect(tone({ is: "cut_off", why: "room" })).toBe("warn");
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
      expect(saveWords({ is: "stopped", why, unsent: null }, true)?.full).not.toBe("Saved");
      expect(saveWords({ is: "stopped", why, unsent }, true)?.tone).toBe("danger");
    }
  });

  it("says of a page that has stopped only what became of the person's edits", () => {
    // With everything stored, the page says why above its text, and the top bar says nothing.
    expect(saveWords({ is: "stopped", why: "invalid", unsent: null }, true)).toBeNull();
    expect(saveWords({ is: "stopped", why: "invalid", unsent }, true)?.full).toBe(
      "These edits were not saved",
    );
  });

  it("says of a page that cannot be read that it cannot, and of edits only when some are unsaved", () => {
    expect(saveWords({ is: "stopped", why: "unreadable", unsent: null }, true)).toMatchObject({
      full: "This page cannot be read",
      tone: "warn",
    });
    expect(saveWords({ is: "stopped", why: "unreadable", unsent }, true)?.full).toBe(
      "This page cannot be read, and your last edits were not saved",
    );
  });

  it("says that the person is signed out, and not that the connection is gone", () => {
    expect(saveWords({ is: "signed_out" }, true)).toMatchObject({
      full: "You are signed out",
      tone: "warn",
    });
  });
});
