import type {
  ChangeValues,
  NamedValue,
  PropertyId,
  PropertyKind,
  PropertyValue,
  RowValues,
  SaidValue,
} from "./types";

/**
 * What a page has of a property, in the words of a request. Here and nowhere else a value becomes one: the
 * screens hold what the server answers with (`PropertyValue`), also for what has only just been typed.
 */

/** The ids of the things that a value names, or `null` for a kind that has one value and no list. */
export function thingsIn(value: PropertyValue): readonly string[] | null {
  switch (value.kind) {
    case "multi_select":
      return value.options.map(({ id }) => id);
    case "tags":
      return value.tags.map(({ id }) => id);
    case "person":
      return value.people.map(({ user_id }) => user_id);
    case "relation":
      return value.pages.map(({ id }) => id);
    case "text":
    case "url":
    case "number":
    case "checkbox":
    case "date":
    case "select":
      return null;
  }
}

/** The kinds that hold several things at once. */
export const holdsSeveral = {
  text: false,
  number: false,
  checkbox: false,
  date: false,
  select: false,
  multi_select: true,
  tags: true,
  person: true,
  relation: true,
  url: false,
} as const satisfies Record<PropertyKind, boolean>;

/** A value as a request says it. `""` is none. */
export function sayValue(value: PropertyValue | null): SaidValue {
  switch (value?.kind) {
    case undefined:
      return "";
    case "text":
      return value.text;
    case "url":
      return value.url;
    case "number":
      return value.number;
    case "checkbox":
      return value.ticked;
    case "date":
      return value.last_day === null ? value.day : `${value.day}/${value.last_day}`;
    case "select":
      return value.option.id;
    case "multi_select":
    case "tags":
    case "person":
    case "relation":
      return [...(thingsIn(value) ?? [])];
  }
}

/** Whether two values say the same, whatever the things in them are called by now. */
export const sameValue = (one: PropertyValue | null, other: PropertyValue | null): boolean =>
  JSON.stringify(sayValue(one)) === JSON.stringify(sayValue(other));

/** Another value for one property of a page: what it was when the person began, and what they made of it. */
export interface CellChange {
  property: PropertyId;
  kind: PropertyKind;
  base: PropertyValue | null;
  next: PropertyValue | null;
}

type Cells = Pick<ChangeValues, "values" | "add" | "remove" | "expected">;
type Said = Record<string, SaidValue>;

const without = (from: readonly string[], those: readonly string[]) =>
  from.filter((id) => !those.includes(id));

/** Leaves out what says nothing, because a request that says it all the same is another one. */
const saidOnly = (parts: Record<keyof Cells, Said>): Cells =>
  Object.fromEntries(Object.entries(parts).filter(([, said]) => Object.keys(said).length > 0));

/**
 * A change of some values of one page. Of what holds several, it says what comes and what goes, so that two
 * people who change one cell at the same time both keep their change. Of anything else it says the whole value,
 * and which one it may replace: if somebody has written another one meanwhile, the server refuses it, and
 * neither is lost. A checkbox is only on or off, so there is nothing to lose.
 */
export function sayCells(changes: readonly CellChange[]): Cells {
  const parts: Record<keyof Cells, Said> = { values: {}, add: {}, remove: {}, expected: {} };
  for (const change of changes) {
    if (holdsSeveral[change.kind]) saySeveral(parts, change);
    else sayOne(parts, change);
  }
  return saidOnly(parts);
}

const idsIn = (value: PropertyValue | null): readonly string[] =>
  value === null ? [] : (thingsIn(value) ?? []);

function saySeveral(parts: Record<keyof Cells, Said>, { property, base, next }: CellChange): void {
  const come = without(idsIn(next), idsIn(base));
  const go = without(idsIn(base), idsIn(next));
  if (come.length > 0) parts.add[property] = come;
  if (go.length > 0) parts.remove[property] = go;
}

function sayOne(
  parts: Record<keyof Cells, Said>,
  { property, kind, base, next }: CellChange,
): void {
  if (kind === "checkbox") {
    parts.values[property] = isTicked(next);
    return;
  }
  parts.values[property] = sayValue(next);
  parts.expected[property] = sayValue(base);
}

/** The same over whatever is there by now: the person has seen it, and wants theirs. */
export function sayAnyway(changes: readonly CellChange[]): Cells {
  const { expected: _, ...cells } = sayCells(changes);
  return cells;
}

/** The same for one row among several. */
export const sayRow = (page_id: RowValues["page_id"], cells: Cells): RowValues => ({
  page_id,
  ...cells,
});

export const isTicked = (value: PropertyValue | null): boolean =>
  value?.kind === "checkbox" && value.ticked;

/** What a row has of a property, out of the values that came with it. */
export const valueIn = (values: readonly NamedValue[], property: PropertyId) =>
  values.find(({ property_id }) => property_id === property)?.value ?? null;
