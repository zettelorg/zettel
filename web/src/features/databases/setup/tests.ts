import { readDay } from "@/api/days";
import type {
  Comparison,
  Database,
  Property,
  PropertyKind,
  RowField,
  RowTest,
  SaidValue,
  View,
} from "@/api/types";
import { dayText } from "@/features/properties";

/** What stands beside a comparison, for somebody to say what it is compared with. */
export type Beside = "nothing" | "text" | "number" | "day" | "things";

/** One way to compare, as it is offered for a kind of property. */
export interface Way {
  id: string;
  label: string;
  is: Comparison;
  beside: Beside;
  /** What it is always compared with: a stretch of days that moves with the calendar. */
  value?: SaidValue;
}

const way = (label: string, is: Comparison, beside: Beside, value?: SaidValue): Way => ({
  id: value === undefined ? is : `${is}:${String(value)}`,
  label,
  is,
  beside,
  ...(value !== undefined && { value }),
});

const empty = [way("is empty", "empty", "nothing"), way("is not empty", "filled", "nothing")];

const words = [
  way("contains", "contains", "text"),
  way("does not contain", "lacks", "text"),
  way("is", "exactly", "text"),
  way("is not", "not", "text"),
  ...empty,
];

const things = [
  way("is any of", "any_of", "things"),
  way("is none of", "none_of", "things"),
  ...empty,
];

const ways: Record<PropertyKind, readonly Way[]> = {
  text: words,
  url: words,
  number: [
    way("is", "exactly", "number"),
    way("is not", "not", "number"),
    way("is more than", "above", "number"),
    way("is at least", "at_least", "number"),
    way("is less than", "below", "number"),
    way("is at most", "at_most", "number"),
    ...empty,
  ],
  checkbox: [
    way("is ticked", "exactly", "nothing", true),
    way("is not ticked", "exactly", "nothing", false),
  ],
  date: [
    way("is today", "exactly", "nothing", "today"),
    way("is in the next 7 days", "within", "nothing", "today/today+7"),
    way("is in the last 7 days", "within", "nothing", "today-7/today"),
    way("is before today", "before", "nothing", "today"),
    way("is on", "exactly", "day"),
    way("is before", "before", "day"),
    way("is after", "after", "day"),
    ...empty,
  ],
  select: things,
  multi_select: things,
  tags: things,
  person: things,
  relation: things,
};

/** The ways to compare a column. The name of a row is a text, and always there. */
export const waysFor = (property: Property | null): readonly Way[] =>
  property === null ? words.filter(({ beside }) => beside !== "nothing") : ways[property.kind];

const sameSaid = (one: SaidValue | undefined, other: SaidValue | undefined) =>
  JSON.stringify(one) === JSON.stringify(other);

/** The way that a test is of: the one with its very value first, such as "is today" before "is on". */
export function wayOf(property: Property | null, test: RowTest): Way | undefined {
  const fitting = waysFor(property).filter(({ is }) => is === test.is);
  return (
    fitting.find(({ value }) => value !== undefined && sameSaid(value, test.value)) ??
    fitting.find(({ value }) => value === undefined)
  );
}

/**
 * What a test or an order is about: a property, the name of the row (`null`), or something that this screen has no words
 * for, such as the day on which a row was made. A program can have said that.
 */
export function aboutIn(
  { columns }: Pick<Database, "columns">,
  { property, field }: { property?: string; field?: RowField },
): Property | null | undefined {
  if (field === "title") return null;
  return columns.find(({ id, name }) => id === property || name === property);
}

const subject = (property: Property | null) =>
  property === null ? ({ field: "title" } as const) : ({ property: property.id } as const);

const starts: Record<Beside, SaidValue | null> = {
  nothing: null,
  text: "",
  number: "",
  day: "",
  things: [],
};

/** A test of a column by a way. What was compared with before stays, if it is of the same sort. */
export function testBy(
  property: Property | null,
  { is, beside, value }: Way,
  before?: RowTest,
): RowTest {
  const was = before === undefined ? undefined : wayOf(property, before);
  const said =
    value ?? (was?.beside === beside && was.value === undefined ? before?.value : starts[beside]);
  return { ...subject(property), is, ...(said != null && { value: said }) };
}

/** The first test that a column gets: the way that most people want of it. */
export function firstTest(property: Property | null): RowTest {
  const [first] = waysFor(property);
  if (first === undefined) throw new Error("Every kind can be compared.");
  return testBy(property, first);
}

/** Whether a test says something already. One that is only begun changes nothing about the rows. */
export function isWhole(test: RowTest, property: Property | null): boolean {
  // Also of something that this screen has no words for.
  if (Array.isArray(test.value)) return test.value.length > 0;
  const beside = wayOf(property, test)?.beside ?? "nothing";
  return beside === "nothing" || (test.value !== undefined && test.value !== "");
}

/**
 * A setup without what says nothing yet: a filter that is only begun changes no row. This is what is asked with and what is saved,
 * so that everybody gets the rows that the person sees.
 */
export function wholeOf<Setup extends Partial<Pick<View, "filters" | "filter_groups">>>(
  database: Pick<Database, "columns">,
  setup: Setup,
): Setup {
  const whole = (tests: readonly RowTest[]) =>
    tests.filter((test) => isWhole(test, aboutIn(database, test) ?? null));
  const { filters, filter_groups: groups } = setup;
  return {
    ...setup,
    ...(filters !== undefined && { filters: whole(filters) }),
    ...(groups !== undefined && {
      filter_groups: groups.map((group) => ({ ...group, filters: whole(group.filters) })),
    }),
  };
}

/** The end of the sentence about a test, after its column and its way. `nameOf` gives a thing its name. */
export function besideText(
  test: RowTest,
  property: Property | null,
  nameOf: (id: string) => string,
): string {
  const beside = wayOf(property, test)?.beside;
  const { value } = test;
  if (beside === undefined || beside === "nothing" || value === undefined) return "";
  if (Array.isArray(value)) return value.map(nameOf).join(", ");
  const text = String(value);
  if (beside === "things") return nameOf(text);
  const day = beside === "day" ? readDay(text) : null;
  return day === null ? text : dayText(day);
}
