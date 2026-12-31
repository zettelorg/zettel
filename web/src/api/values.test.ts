import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { addDays, addMonths, daysBetween, readDay, weekStart } from "./days";
import type { PropertyValue } from "./types";
import { onto, sayCells, sayValue } from "./values";

const property = testId("PropertyId", 1);
const [ana, ben, cy] = [1, 2, 3].map((n) => ({
  user_id: testId("UserId", n),
  display_name: `Person ${n}`,
}));
if (ana === undefined || ben === undefined || cy === undefined) throw new Error("three people");
const people = (
  ...those: { user_id: typeof ana.user_id; display_name: string }[]
): PropertyValue => ({
  kind: "person",
  people: those,
});
const text = (words: string): PropertyValue => ({ kind: "text", text: words });

describe("a change of a cell, as a request says it", () => {
  it("names of several things what comes and what goes, and of the others nothing", () => {
    const change = {
      property,
      kind: "person",
      base: people(ana, ben),
      next: people(ana, cy),
    } as const;
    expect(sayCells([change])).toEqual({
      add: { [property]: [cy.user_id] },
      remove: { [property]: [ben.user_id] },
    });
  });

  it("says of one value which one it may replace", () => {
    const change = { property, kind: "text", base: null, next: text("new") } as const;
    expect(sayCells([change])).toEqual({
      values: { [property]: "new" },
      expected: { [property]: "" },
    });
  });

  it("goes onto another value as what has come and what has gone", () => {
    const change = { kind: "person", base: people(ana), next: people(ben) } as const;
    expect(onto(people(ana, cy), change)).toEqual(people(cy, ben));
    expect(onto(people(ana), { ...change, next: null })).toBeNull();
    expect(onto(text("theirs"), { kind: "text", base: null, next: text("mine") })).toEqual(
      text("mine"),
    );
  });

  it("says of a checkbox that was never ticked that it was not", () => {
    const next = { kind: "checkbox", ticked: true } as const;
    expect(sayCells([{ property, kind: "checkbox", base: null, next }])).toEqual({
      values: { [property]: true },
      expected: { [property]: false },
    });
  });

  it("says several days as the first and the last", () => {
    const [day, last_day] = [readDay("2026-05-01"), readDay("2026-05-03")];
    if (day === null) throw new Error("a day");
    expect(sayValue({ kind: "date", day, last_day })).toBe("2026-05-01/2026-05-03");
    expect(sayValue(null)).toBe("");
  });
});

describe("days", () => {
  const day = (written: string) => {
    const read = readDay(written);
    if (read === null) throw new Error(`${written} is no day`);
    return read;
  };

  it("go over the ends of months and years", () => {
    expect(addDays(day("2026-12-31"), 1)).toBe("2027-01-01");
    expect(addDays(day("2028-03-01"), -1)).toBe("2028-02-29");
    expect(daysBetween(day("2026-12-31"), day("2027-01-02"))).toBe(2);
    expect(addMonths(day("2026-01-31"), 1)).toBe("2026-02-28");
    expect(addMonths(day("2026-01-15"), -1)).toBe("2025-12-15");
  });

  it("are in weeks that begin when the person's do", () => {
    // A Thursday.
    expect(weekStart(day("2026-12-31"), 1)).toBe("2026-12-28");
    expect(weekStart(day("2026-12-31"), 0)).toBe("2026-12-27");
    expect(weekStart(day("2026-12-28"), 1)).toBe("2026-12-28");
  });

  it("are none that the calendar does not have", () => {
    expect(readDay("2026-02-30")).toBeNull();
    expect(readDay("2026-2-3")).toBeNull();
  });
});
