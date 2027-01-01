import { seen, type Seen } from "./seen";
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
 * neither is lost.
 */
export function sayCells(changes: readonly CellChange[]): Seen<Cells> {
  const parts: Record<keyof Cells, Said> = { values: {}, add: {}, remove: {}, expected: {} };
  for (const change of changes) {
    if (holdsSeveral[change.kind]) saySeveral(parts, change);
    else sayOne(parts, change);
  }
  return seen(saidOnly(parts));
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
  // A box without a value is one that is not ticked.
  const say = (value: PropertyValue | null) =>
    kind === "checkbox" ? isTicked(value) : sayValue(value);
  parts.values[property] = say(next);
  parts.expected[property] = say(base);
}

const idOf = (thing: { id: string } | { user_id: string }): string =>
  "id" in thing ? thing.id : thing.user_id;

type Three<One> = readonly [now: One, base: One, next: One];

/** What is in `now`, with what came between `base` and `next` and without what went. */
function brought<Thing extends { id: string } | { user_id: string }>(
  values: Three<PropertyValue | null>,
  listIn: (value: PropertyValue) => readonly Thing[],
): Thing[] {
  const [now, base, next] = values.map((value) => (value === null ? [] : listIn(value)));
  const had = new Set(base?.map(idOf));
  const has = new Set(next?.map(idOf));
  const kept = now?.filter((thing) => !had.has(idOf(thing)) || has.has(idOf(thing))) ?? [];
  const here = new Set(kept.map(idOf));
  return [
    ...kept,
    ...(next?.filter((thing) => !had.has(idOf(thing)) && !here.has(idOf(thing))) ?? []),
  ];
}

/**
 * What a change of a cell with several things makes of another value of that cell: what has come comes to it, and what went
 * goes from it. Of any other kind it is the value of the change.
 */
export function onto(
  now: PropertyValue | null,
  { kind, base, next }: Pick<CellChange, "kind" | "base" | "next">,
): PropertyValue | null {
  const value = severalOf(kind, now, base, next);
  if (value === undefined) return next;
  const isHidden = value.kind === "relation" && value.has_hidden;
  return thingsIn(value)?.length === 0 && !isHidden ? null : value;
}

function severalOf(
  kind: PropertyKind,
  ...values: Three<PropertyValue | null>
): PropertyValue | undefined {
  switch (kind) {
    case "multi_select":
      return { kind, options: brought(values, (one) => (one.kind === kind ? one.options : [])) };
    case "tags":
      return { kind, tags: brought(values, (one) => (one.kind === kind ? one.tags : [])) };
    case "person":
      return { kind, people: brought(values, (one) => (one.kind === kind ? one.people : [])) };
    case "relation":
      return {
        kind,
        pages: brought(values, (one) => (one.kind === kind ? one.pages : [])),
        has_hidden: values.some((one) => one?.kind === kind && one.has_hidden),
      };
    case "text":
    case "url":
    case "number":
    case "checkbox":
    case "date":
    case "select":
      return undefined;
  }
}

/** The same for one row among several. */
export const sayRow = (page_id: RowValues["page_id"], cells: Seen<Cells>): Seen<RowValues> => ({
  page_id,
  ...cells,
});

export const isTicked = (value: PropertyValue | null): boolean =>
  value?.kind === "checkbox" && value.ticked;

/** What a row has of a property, out of the values that came with it. */
export const valueIn = (values: readonly NamedValue[], property: PropertyId) =>
  values.find(({ property_id }) => property_id === property)?.value ?? null;
