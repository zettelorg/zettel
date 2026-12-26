import { describe, expect, it } from "vitest";

import { lastUsed } from "./last-used";

const now = Date.parse("2026-12-25T15:00:00.000000Z");

describe("when a connection was last used", () => {
  it.each([
    ["2026-12-25T14:59:30.000000Z", "Last used today"],
    ["2026-12-25T00:10:00.000000Z", "Last used today"],
    ["2026-12-24T09:30:00.000000Z", "Last used yesterday"],
    ["2026-12-22T15:00:00.000000Z", "Last used 3 days ago"],
    ["2026-11-20T15:00:00.000000Z", "Last used last month"],
    ["2026-07-01T15:00:00.000000Z", "Last used 6 months ago"],
    ["2024-12-25T15:00:00.000000Z", "Last used 2 years ago"],
  ])("says for %s: %s", (at, text) => {
    expect(lastUsed(at, now)).toBe(text);
  });

  it("says so when nobody has signed in through it yet", () => {
    expect(lastUsed(null, now)).toBe("Not used yet");
  });

  it("does not say that a clock that runs ahead is in the future", () => {
    expect(lastUsed("2026-12-25T15:02:00.000000Z", now)).toBe("Last used today");
  });
});
