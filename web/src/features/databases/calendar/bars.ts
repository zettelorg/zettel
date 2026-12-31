import { addDays, daysBetween } from "@/api/days";
import type { Day, PageId } from "@/api/types";

/** A row of the database as a calendar sees it: from its first day to its last. */
export interface Entry {
  id: PageId;
  first: Day;
  last: Day;
}

/** The part of an entry in one week: a bar from one day to another, in one of the lanes below each other. */
export interface Bar {
  id: PageId;
  /** 0 to 6. */
  from: number;
  /** How many days of this week it has. */
  days: number;
  lane: number;
  /** Whether it begins before this week, and whether it goes on after it. */
  goesBefore: boolean;
  goesAfter: boolean;
}

const byStart = (a: Entry, b: Entry) =>
  daysBetween(b.first, a.first) || daysBetween(b.first, b.last) - daysBetween(a.first, a.last);

/**
 * Lays the entries of a week below each other, so that no two are on one day in one lane. The earlier and the longer ones come
 * first, and before them the one that somebody carries: it is always to be seen.
 */
export function barsOf(
  week: readonly Day[],
  entries: readonly Entry[],
  carried: PageId | null = null,
): Bar[] {
  const [start, end] = [week[0], week.at(-1)];
  if (start === undefined || end === undefined) return [];
  /** By lane, the first day that is free in it. */
  const free: number[] = [];
  return entries
    .filter(({ first, last }) => first <= end && last >= start)
    .sort((a, b) => Number(b.id === carried) - Number(a.id === carried) || byStart(a, b))
    .map(({ id, first, last }) => {
      const from = Math.max(0, daysBetween(start, first));
      const to = Math.min(week.length - 1, daysBetween(start, last));
      const open = free.findIndex((day) => day <= from);
      const lane = open < 0 ? free.length : open;
      free[lane] = to + 1;
      const days = to - from + 1;
      return { id, from, days, lane, goesBefore: first < start, goesAfter: last > end };
    });
}

/** The same entry some days later, or earlier: it stays as long as it is. */
export const shifted = <One extends Entry>(entry: One, by: number): One => ({
  ...entry,
  first: addDays(entry.first, by),
  last: addDays(entry.last, by),
});

/** The days in weeks. */
export const weeksOf = (days: readonly Day[]): Day[][] =>
  Array.from({ length: Math.ceil(days.length / 7) }, (_, at) => days.slice(at * 7, at * 7 + 7));
