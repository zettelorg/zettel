import { describe, expect, it } from "vitest";

import { waitText } from "./wait-text";

describe("how long to wait", () => {
  it.each([
    [1, "Wait 1 second,"],
    [59, "Wait 59 seconds,"],
    [90, "Wait 90 seconds,"],
    [91, "Wait 2 minutes,"],
    [3600, "Wait 60 minutes,"],
  ])("%d s reads as '%s'", (seconds, text) => {
    expect(waitText(seconds)).toContain(text);
  });

  it("says so without a number when the server gave none", () => {
    expect(waitText(null)).toBe("Too many attempts. Wait a moment, then try again.");
  });
});
