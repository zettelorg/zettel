import { describe, expect, it } from "vitest";

import { testTime } from "@/test/ids";
import { byAna, throughClaude } from "@/test/history";

import { called, contributorNames, dayOf, lastEditedBy, lettersMore, lossWords } from "./words";

const ana = byAna.person;

describe("who last edited a page", () => {
  it.each([
    [null, "Last edited"],
    [byAna, "Last edited by Ana"],
    [throughClaude, "Last edited by Ana through Claude"],
    [
      { person: ana, through: { kind: "mcp", token: null } } as const,
      "Last edited by Ana through an AI assistant",
    ],
    [
      { person: ana, through: { kind: "rest", token: "Backup" } } as const,
      "Last edited by Ana through Backup",
    ],
    [
      { person: ana, through: { kind: "rest", token: null } } as const,
      "Last edited by Ana through a script",
    ],
    [{ person: ana, through: { kind: "import" } } as const, "Imported by Ana"],
  ])("%j is said as %s", (editor, sentence) => {
    expect(lastEditedBy(editor)).toBe(sentence);
  });

  it("names somebody twice who typed and also let a program write", () => {
    expect(contributorNames([byAna, throughClaude])).toBe("Ana, Ana through Claude");
  });
});

describe("the words of a version", () => {
  it("puts the versions of one day under one name, whatever the time", () => {
    const now = testTime("2026-12-03T12:00:00");
    expect(dayOf(testTime("2026-12-03T00:05:00"), now)).toBe("Today");
    expect(dayOf(testTime("2026-12-02T23:55:00"), now)).toBe("Yesterday");
    expect(dayOf(testTime("2026-11-30T12:00:00"), now)).toBe(
      dayOf(testTime("2026-11-30T01:00:00"), now),
    );
    expect(dayOf(testTime("2025-11-30T12:00:00"), now)).toContain("2025");
  });

  it("calls a version by its name where it has one", () => {
    const at = testTime("2026-12-03T12:00:00");
    expect(called({ name: null, at })).toMatch(/^the version of /);
    expect(called({ name: "Before the move", at })).toMatch(/^“Before the move”, the version of /);
  });

  it("says how much longer or shorter the text got, and nothing where nobody counted", () => {
    expect(lettersMore(120)).toEqual({ short: "+120", full: "120 letters more" });
    expect(lettersMore(-1)).toEqual({ short: "\u22121", full: "1 letter fewer" });
    expect(lettersMore(null)).toBeNull();
    // Words may have taken the place of others that are as long.
    expect(lettersMore(0)).toBeNull();
  });

  it("says what a restore could not bring back", () => {
    expect(lossWords([])).toBe("");
    expect(lossWords(["comment", "unknown_block"])).toMatch(/Comments.*plain text\.$/);
  });
});
