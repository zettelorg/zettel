import { timestamp } from "@/api/boundary";
import type { Timestamp } from "@/api/types";

const two = (n: number) => String(n).padStart(2, "0");

/** A day as a date field writes it, `2027-01-31`, in the time zone of the person. */
const written = (at: Date) => `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`;

/** The day a link ends on, as its field shows it: the day in which that moment is for the person. */
export const dayOf = (at: Timestamp): string => written(new Date(at));

/** Today, the first day that a link can end on. */
export const today = (): string => written(new Date());

/**
 * The last moment of a day that was picked, where the person is. A link that "ends on Friday"
 * works through their Friday. `null` for what a date field holds while a day is being typed.
 */
export function endOf(day: string): Timestamp | null {
  const parts = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (parts === null) return null;
  const [, year, month, date] = parts.map(Number);
  if (year === undefined || month === undefined || date === undefined) return null;
  const end = new Date(year, month - 1, date, 23, 59, 59, 999);
  // "31 February" is a day in March to `Date`, and no day to anybody else.
  return written(end) === day ? timestamp(end) : null;
}

/**
 * Whether the moment at which a link ends has come, by the clock of the person. The server ends
 * such a link for good at that moment, so a row says this only until the list is asked for again.
 */
export const isOver = (ends_at: Timestamp | null): boolean =>
  ends_at !== null && Date.parse(ends_at) <= Date.now();
