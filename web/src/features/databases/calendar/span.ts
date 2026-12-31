import { addDays, addMonths, daysBetween, monthStart, today, weekStart } from "@/api/days";
import type { Day } from "@/api/types";

/** What a calendar shows: the month or the week with this day in it. */
export interface Span {
  scale: "month" | "week";
  day: Day;
}

/** Countries that begin their week on another day than Monday, for a browser that does not say it. */
const SUNDAY = new Set(
  "AG AS AU BD BR BS BT BW BZ CA CO DM DO ET GT GU HK HN ID IL IN JM JP KE KH KR LA MH MM MO MT MX MZ NI NP PA PE PH PK PR PT PY SA SG SV TH TT TW UM US VE VI WS YE ZA ZW".split(
    " ",
  ),
);
const SATURDAY = new Set("AE AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY".split(" "));

/** What a browser knows of a week. Not every one does. */
function toldFirstDay(locale: Intl.Locale): number | null {
  const info: unknown =
    "getWeekInfo" in locale && typeof locale.getWeekInfo === "function"
      ? Reflect.apply(locale.getWeekInfo, locale, [])
      : "weekInfo" in locale
        ? locale.weekInfo
        : null;
  if (typeof info !== "object" || info === null || !("firstDay" in info)) return null;
  // It counts Monday as 1 and Sunday as 7.
  return typeof info.firstDay === "number" ? info.firstDay % 7 : null;
}

/** On which day the person's week begins, by the language and the country of their browser. 0 is Sunday. */
export function firstWeekday(language = navigator.language): number {
  const locale = new Intl.Locale(language);
  const told = toldFirstDay(locale);
  if (told !== null) return told;
  const region = locale.maximize().region ?? "";
  if (SUNDAY.has(region)) return 0;
  return SATURDAY.has(region) ? 6 : 1;
}

export const spanNow = (scale: Span["scale"]): Span => ({ scale, day: today() });

/** The span before or after. */
export const nextSpan = ({ scale, day }: Span, by: 1 | -1): Span => ({
  scale,
  day: scale === "week" ? addDays(day, 7 * by) : addMonths(monthStart(day), by),
});

/** All days that are drawn: whole weeks, also of a month that begins in the middle of one. */
export function daysIn({ scale, day }: Span, first: number): Day[] {
  const start = weekStart(scale === "week" ? day : monthStart(day), first);
  const after = scale === "week" ? addDays(start, 7) : addMonths(monthStart(day), 1);
  const count = Math.ceil(daysBetween(start, after) / 7) * 7;
  return Array.from({ length: count }, (_, at) => addDays(start, at));
}
