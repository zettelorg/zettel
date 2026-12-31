import { describe, expect, it } from "vitest";

import { addDays, daysBetween, readDay } from "@/api/days";
import type { Day } from "@/api/types";
import { testId } from "@/test/ids";

import { barsOf, type Entry, shifted, weeksOf } from "./bars";
import { daysIn, firstWeekday, nextSpan } from "./span";

function day(written: string): Day {
  const read = readDay(written);
  if (read === null) throw new Error(`${written} is no day`);
  return read;
}

const entry = (n: number, first: string, last = first): Entry => ({
  id: testId("PageId", n),
  first: day(first),
  last: day(last),
});

describe("the days of a calendar", () => {
  it("are whole weeks around a month", () => {
    const days = daysIn({ scale: "month", day: day("2026-12-31") }, 1);
    expect([days[0], days.at(-1), days.length]).toEqual(["2026-11-30", "2027-01-03", 35]);
    const fromSunday = daysIn({ scale: "month", day: day("2026-12-31") }, 0);
    expect([fromSunday[0], fromSunday.at(-1)]).toEqual(["2026-11-29", "2027-01-02"]);
  });

  it("are the seven of a week", () => {
    const days = daysIn({ scale: "week", day: day("2026-12-31") }, 1);
    expect([days[0], days.length]).toEqual(["2026-12-28", 7]);
  });

  it("go on by a month or by a week", () => {
    expect(nextSpan({ scale: "month", day: day("2026-12-31") }, 1).day).toBe("2027-01-01");
    expect(nextSpan({ scale: "week", day: day("2026-12-31") }, -1).day).toBe("2026-12-24");
  });

  it.each([
    ["en-US", 0],
    ["en-GB", 1],
    ["nl", 1],
    ["ar-EG", 6],
  ])("begin their week for %s as people there do", (language, first) => {
    expect(firstWeekday(language)).toBe(first);
  });
});

describe("the bars of a week", () => {
  const week = daysIn({ scale: "week", day: day("2026-12-31") }, 1);

  it("go from day to day, and say whether they go on", () => {
    const bars = barsOf(week, [
      entry(1, "2026-12-20", "2026-12-29"),
      entry(2, "2027-01-02", "2027-01-09"),
    ]);
    expect(bars).toMatchObject([
      { from: 0, days: 2, lane: 0, goesBefore: true, goesAfter: false },
      { from: 5, days: 2, lane: 0, goesBefore: false, goesAfter: true },
    ]);
  });

  it("never lie on each other, and leave none out", () => {
    let seed = 3;
    const next = (most: number) => (seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648) % most;
    for (let turn = 0; turn < 200; turn += 1) {
      const entries = Array.from({ length: next(12) }, (_, n): Entry => {
        const first = addDays(week[0] ?? day("2026-12-28"), next(14) - 4);
        return { id: testId("PageId", n + 1), first, last: addDays(first, next(6)) };
      });
      const bars = barsOf(week, entries);
      const taken = bars.flatMap((bar) =>
        Array.from({ length: bar.days }, (_, at) => `${bar.lane}:${bar.from + at}`),
      );
      expect(new Set(taken).size).toBe(taken.length);
      const [start, end] = [week[0] ?? "", week.at(-1) ?? ""];
      const here = entries.filter(({ first, last }) => first <= end && last >= start);
      expect(bars.map(({ id }) => id).sort()).toEqual(here.map(({ id }) => id).sort());
    }
  });
});

it("a row that goes to another day stays as long as it was", () => {
  const moved = shifted(entry(1, "2026-12-30", "2027-01-02"), 3);
  expect(moved).toMatchObject({ first: "2027-01-02", last: "2027-01-05" });
  expect(daysBetween(moved.first, moved.last)).toBe(3);
});

it("days are parted into weeks", () => {
  expect(weeksOf(daysIn({ scale: "month", day: day("2026-12-31") }, 1))).toHaveLength(5);
});
