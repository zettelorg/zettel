import { describe, expect, it } from "vitest";

import type { DateRange } from "@/api/search";

import { rangeLabel, readRange } from "./dates";

describe("the days somebody means", () => {
  it.each<[string, unknown]>([
    ["today", { range: "today" }],
    ["Today", { range: "today" }],
    ["week", { range: "last_days", days: 7 }],
    ["month", { range: "last_days", days: 30 }],
    ["year", { range: "last_days", days: 365 }],
    ["14d", { range: "last_days", days: 14 }],
    ["yesterday", { range: "between", from: "2026-12-25", to: "2026-12-25" }],
    ["YESTERDAY", { range: "between", from: "2026-12-25", to: "2026-12-25" }],
    ["2026", { range: "between", from: "2026-01-01", to: "2026-12-31" }],
    ["2026-12", { range: "between", from: "2026-12-01", to: "2026-12-31" }],
    ["2024-02", { range: "between", from: "2024-02-01", to: "2024-02-29" }],
    ["2026-02", { range: "between", from: "2026-02-01", to: "2026-02-28" }],
    ["2026-12-25", { range: "between", from: "2026-12-25", to: "2026-12-25" }],
    ["2026-11..2026-12-24", { range: "between", from: "2026-11-01", to: "2026-12-24" }],
    ["2025..2026", { range: "between", from: "2025-01-01", to: "2026-12-31" }],
  ])("reads %o", (text, expected) => {
    expect(readRange(text, Date.parse("2026-12-26T00:30:00Z"))).toEqual(expected);
  });

  it("counts yesterday back over the end of a month and of a year", () => {
    expect(readRange("yesterday", Date.parse("2027-01-01T08:00:00Z"))).toMatchObject({
      from: "2026-12-31",
    });
    expect(readRange("yesterday", Date.parse("2028-03-01T08:00:00Z"))).toMatchObject({
      from: "2028-02-29",
    });
  });

  it.each([
    "",
    "tomorrow",
    "0d",
    "d",
    "2026-13",
    "2026-02-30",
    "26-12-25",
    "2026-12-25..2026-12-01",
    "2026..2027..2028",
    "2026-1",
    "..",
  ])("does not read %o", (text) => {
    expect(readRange(text)).toBeNull();
  });
});

describe("a range in words", () => {
  it.each<[string, string]>([
    ["today", "today"],
    ["week", "in the last 7 days"],
    ["1d", "in the last day"],
    ["2026-12-25", "on 2026-12-25"],
    ["2026-12", "2026-12-01 to 2026-12-31"],
  ])("%o reads %o", (text, expected) => {
    const range: DateRange | null = readRange(text);
    expect(range === null ? null : rangeLabel(range)).toBe(expected);
  });
});
