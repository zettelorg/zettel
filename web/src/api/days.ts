import { parseText } from "./boundary";
import type { Day } from "./types";

/**
 * Days as the server writes them, "2026-05-01", without a time and without a zone: a date that somebody put on a
 * page is the same day for everybody. They compare as text. All sums go through UTC, where every day has 24 hours.
 */

const DAY_MS = 24 * 60 * 60 * 1000;

/** The day with these numbers, or `null` where the calendar has none: no 31 April. `month` counts from 1. */
export function dayOf(year: number, month: number, date: number): Day | null {
  const at = new Date(0);
  at.setUTCFullYear(year, month - 1, date);
  const isThatDay = at.getUTCMonth() === month - 1 && at.getUTCDate() === date;
  const text = Number.isNaN(at.getTime()) ? "" : at.toISOString().slice(0, 10);
  return isThatDay && year > 0 ? parseText("Day", text) : null;
}

/** Midnight in UTC at the start of the day, for sums and for writing it out. */
export function utcOf(day: Day): Date {
  return new Date(`${day}T00:00:00Z`);
}

function fromUtc(at: number): Day {
  const day = parseText("Day", new Date(at).toISOString().slice(0, 10));
  if (day === null) throw new RangeError("no day of the calendar");
  return day;
}

export const addDays = (day: Day, count: number): Day =>
  fromUtc(utcOf(day).getTime() + count * DAY_MS);

/** How many days lie between two: 1 from a day to the next one. */
export const daysBetween = (from: Day, to: Day): number =>
  Math.round((utcOf(to).getTime() - utcOf(from).getTime()) / DAY_MS);

/** Which day it is where the person is. */
export function today(now = new Date()): Day {
  const day = dayOf(now.getFullYear(), now.getMonth() + 1, now.getDate());
  if (day === null) throw new RangeError("this clock has no day");
  return day;
}

/** What somebody has typed or chosen, if there is such a day in the calendar. */
export function readDay(text: string): Day | null {
  const [, year = "", month = "", date = ""] = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text) ?? [];
  return year === "" ? null : dayOf(Number(year), Number(month), Number(date));
}

/** 0 is Sunday, as `Date` counts them. */
export const weekdayOf = (day: Day): number => utcOf(day).getUTCDay();

/** The first day of the week that `day` is in. */
export const weekStart = (day: Day, firstWeekday: number): Day =>
  addDays(day, -((weekdayOf(day) - firstWeekday + 7) % 7));

export const monthStart = (day: Day): Day => addDays(day, 1 - utcOf(day).getUTCDate());

/** The same date some months later, or the last one of a month that is shorter. */
export function addMonths(day: Day, count: number): Day {
  const at = utcOf(monthStart(day));
  at.setUTCMonth(at.getUTCMonth() + count);
  const start = fromUtc(at.getTime());
  at.setUTCMonth(at.getUTCMonth() + 1);
  const last = daysBetween(start, fromUtc(at.getTime())) - 1;
  return addDays(start, Math.min(last, utcOf(day).getUTCDate() - 1));
}
