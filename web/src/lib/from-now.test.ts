import { describe, expect, it } from "vitest";

import { brieflyFromNow } from "./from-now";

describe("a time where room is short", () => {
  const now = "2026-12-27T12:00:00.000Z";
  const ago = (seconds: number) => new Date(Date.parse(now) - seconds * 1000).toISOString();

  it("counts in the largest unit that fits, and names the day from a week on", () => {
    expect(brieflyFromNow(ago(10), now)).toBe("just now");
    expect(brieflyFromNow(ago(5 * 60), now)).toMatch(/5\s?m/);
    expect(brieflyFromNow(ago(3 * 3600), now)).toMatch(/3\s?h/);
    expect(brieflyFromNow(ago(2 * 86_400), now)).toMatch(/2\s?d/);
    expect(brieflyFromNow(ago(24 * 86_400), now)).toMatch(/3/);
    expect(brieflyFromNow(ago(24 * 86_400), now)).not.toContain("2026");
  });

  it("says the year of a day in another year", () => {
    expect(brieflyFromNow("2025-03-09T12:00:00.000Z", now)).toContain("2025");
  });
});
