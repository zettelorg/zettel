import { parseText } from "@/api/boundary";
import type { DateRange, Day } from "@/api/types";

/**
 * The days somebody means by a word or a date after `edited:` or `created:`, and how a range is
 * called on its chip. Days are the server's, in UTC.
 */

const DAYS = { week: 7, month: 30, year: 365 } as const;
const isWord = (word: string): word is keyof typeof DAYS => word in DAYS;

const two = (number: number) => String(number).padStart(2, "0");

/** The day with these numbers, if the calendar has it. */
function day(year: number, month: number, date: number): Day | null {
  const at = new Date(Date.UTC(year, month - 1, date));
  const real = at.getUTCFullYear() === year && at.getUTCMonth() === month - 1;
  return real
    ? parseText("Day", `${String(year).padStart(4, "0")}-${two(month)}-${two(date)}`)
    : null;
}

/** How many days a month has: the day before the first of the next one. */
const lastOf = (year: number, month: number) => new Date(Date.UTC(year, month, 0)).getUTCDate();

/** The first and the last day of `2026`, `2026-12` or `2026-12-25`. */
function span(text: string): { from: Day; to: Day } | null {
  const read = /^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?$/.exec(text);
  if (read === null) return null;
  const [year, month, date] = [Number(read[1]), read[2], read[3]].map((part) =>
    part === undefined ? null : Number(part),
  );
  if (year === null || year === undefined) return null;
  const first = day(year, month ?? 1, date ?? 1);
  const last = day(year, month ?? 12, date ?? lastOf(year, month ?? 12));
  return first === null || last === null ? null : { from: first, to: last };
}

/**
 * What `today`, `week`, `month`, `year`, `14d`, a year, a month, a day, or two of those with `..`
 * between them mean. `null` for anything else.
 */
export function readRange(text: string): DateRange | null {
  const word = text.toLowerCase();
  if (word === "today") return { range: "today" };
  if (isWord(word)) return { range: "last_days", days: DAYS[word] };
  const days = /^(\d{1,4})d$/.exec(word);
  if (days !== null) {
    const count = Number(days[1]);
    return count > 0 ? { range: "last_days", days: count } : null;
  }
  const [start, end, more] = word.split("..");
  const [from, to] = [span(start ?? ""), span(end ?? start ?? "")];
  if (more !== undefined || from === null || to === null || from.from > to.to) return null;
  return { range: "between", from: from.from, to: to.to };
}

/** The ranges a list offers, in its order. */
export const offeredRanges: readonly { word: string; range: DateRange }[] = [
  { word: "today", range: { range: "today" } },
  { word: "week", range: { range: "last_days", days: 7 } },
  { word: "month", range: { range: "last_days", days: 30 } },
  { word: "year", range: { range: "last_days", days: 365 } },
];

/** A range in words, as it reads after "Edited" or "Created". */
export function rangeLabel(within: DateRange): string {
  switch (within.range) {
    case "today":
      return "today";
    case "last_days":
      return within.days === 1 ? "in the last day" : `in the last ${within.days} days`;
    case "between":
      return within.from === within.to ? `on ${within.from}` : `${within.from} to ${within.to}`;
  }
}
