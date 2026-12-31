import { today, utcOf } from "@/api/days";
import type { Day, PropertyValue } from "@/api/types";

/** A value in words: for the eye in the language of the person, and for a spreadsheet as it takes one. */

const numbers = new Intl.NumberFormat(undefined, { maximumFractionDigits: 15 });
const short = { timeZone: "UTC", day: "numeric", month: "short" } as const;
const inYear = new Intl.DateTimeFormat(undefined, short);
const ofYear = new Intl.DateTimeFormat(undefined, { ...short, year: "numeric" });

const isThisYear = (day: Day) => day.slice(0, 4) === today().slice(0, 4);

/** A day in the words of the person. The year is left out while it is this one. */
export const dayText = (day: Day): string => (isThisYear(day) ? inYear : ofYear).format(utcOf(day));

export function daysText(first: Day, last: Day | null): string {
  if (last === null) return dayText(first);
  const days = isThisYear(first) && isThisYear(last) ? inYear : ofYear;
  return days.formatRange(utcOf(first), utcOf(last));
}

export const numberText = (number: number): string => numbers.format(number);

/** The names of what a value holds, or what it says. */
export function namesIn(value: PropertyValue): string[] {
  switch (value.kind) {
    case "text":
      return [value.text];
    case "url":
      return [value.url];
    case "number":
      return [numberText(value.number)];
    case "checkbox":
      return [value.ticked ? "Yes" : "No"];
    case "date":
      return [daysText(value.day, value.last_day)];
    case "select":
      return [value.option.name];
    case "multi_select":
      return value.options.map(({ name }) => name);
    case "tags":
      return value.tags.map(({ name }) => name);
    case "person":
      return value.people.map(({ display_name }) => display_name);
    case "relation":
      return [
        ...value.pages.map(({ title }) => title || "Untitled"),
        ...(value.has_hidden ? ["Pages you cannot open"] : []),
      ];
  }
}

/** What a screen reader is told of a value, and what a sentence says of it. */
export const valueText = (value: PropertyValue | null): string =>
  value === null ? "" : namesIn(value).join(", ");

/** A name among others: in quotes if it would be read as two. */
const quoted = (name: string): string =>
  /[,;"\n]/.test(name) ? `"${name.replaceAll('"', '""')}"` : name;

/** The same as a cell of a spreadsheet, which reads it back as what it is. */
export function plainText(value: PropertyValue | null): string {
  switch (value?.kind) {
    case undefined:
      return "";
    case "number":
      return String(value.number);
    case "checkbox":
      return value.ticked ? "TRUE" : "FALSE";
    case "date":
      return value.last_day === null ? value.day : `${value.day}/${value.last_day}`;
    case "text":
    case "url":
    case "select":
      return namesIn(value).join(", ");
    case "multi_select":
    case "tags":
    case "person":
    case "relation":
      return namesIn(value).map(quoted).join(", ");
  }
}
