const dates = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
const moments = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const distances = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

const minute = 60;
const hour = 60 * minute;
const day = 24 * hour;

/** Up to which distance, in seconds, a unit is the one to count in. */
const units: readonly (readonly [upTo: number, unit: Intl.RelativeTimeFormatUnit, size: number])[] =
  [
    [hour, "minute", minute],
    [day, "hour", hour],
    [30 * day, "day", day],
    [365 * day, "month", 30 * day],
    [Infinity, "year", 365 * day],
  ];

/** "3 Dec 2026, 14:02": the day and the time of `at`, which is a time as the server writes it. */
export const momentOf = (at: string): string => moments.format(new Date(at));

/**
 * "3 days ago", "in 2 months", "just now": how far `at` is from `now`. Both are times as the
 * server writes them.
 */
export function fromNow(at: string, now: string): string {
  const seconds = (Date.parse(at) - Date.parse(now)) / 1000;
  const distance = Math.abs(seconds);
  if (distance < 45) return "just now";
  for (const [upTo, unit, size] of units) {
    if (distance < upTo) return distances.format(Math.round(seconds / size), unit);
  }
  return dates.format(new Date(at));
}

const brief = new Intl.RelativeTimeFormat(undefined, { numeric: "always", style: "narrow" });
const sameYear = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });

/**
 * The same for where room is short, as in a top bar: "just now", "5m ago", "3h ago", "2d ago", and
 * from a week on the day, "3 Dec", with its year when that is another one than now.
 */
export function brieflyFromNow(at: string, now: string): string {
  const seconds = (Date.parse(at) - Date.parse(now)) / 1000;
  const distance = Math.abs(seconds);
  if (distance < 45) return "just now";
  for (const [upTo, unit, size] of units.slice(0, 2)) {
    if (distance < upTo) return brief.format(Math.round(seconds / size), unit);
  }
  if (distance < 7 * day) return brief.format(Math.round(seconds / day), "day");
  const then = new Date(at);
  const isThisYear = then.getFullYear() === new Date(now).getFullYear();
  return (isThisYear ? sameYear : dates).format(then);
}
