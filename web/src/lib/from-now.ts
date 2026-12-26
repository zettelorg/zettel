const dates = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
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
