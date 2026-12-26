const day = 86_400_000;

/** In English like the sentence around it, whatever language the browser prefers for dates. */
const distances = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

/**
 * When somebody last signed in through a connection, to the day: enough to notice one that is
 * never used, or one that somebody else uses. `at` is a `Timestamp` of the server, `now` in
 * milliseconds. A time ahead of this computer's clock counts as now.
 */
export function lastUsed(at: string | null, now: number): string {
  if (at === null) return "Not used yet";
  const days = Math.max(0, Math.floor((now - Date.parse(at)) / day));
  if (days < 30) return `Last used ${distances.format(-days, "day")}`;
  if (days < 365) return `Last used ${distances.format(-Math.round(days / 30), "month")}`;
  return `Last used ${distances.format(-Math.round(days / 365), "year")}`;
}
