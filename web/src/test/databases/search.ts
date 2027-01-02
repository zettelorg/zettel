import { parseText } from "@/api/boundary";
import type {
  Comparison,
  Database,
  GroupKey,
  PageId,
  PropertyId,
  PropertyRef,
  PropertyValue,
  Row,
  RowList,
  RowPlace,
  RowSort,
  RowTest,
  RowsGroup,
  SearchRows,
  View,
} from "@/api/types";
import { isTicked, sayValue, thingsIn, valueIn } from "@/api/values";

/**
 * How the server of a test finds rows: as the real one does, as far as the screens need it. It is written
 * apart from the code that it tests, and plainly: all rows, sorted anew for each question.
 */

export interface StoredRow {
  row: Row;
  /** Its place by hand. */
  at: number;
}

type Setup = Pick<View, "filters" | "fits" | "sorts" | "group_by" | "date_property">;
type Key = readonly (string | number)[];

const DATE = /^(\d{4}-\d{2}-\d{2})(?:\/(\d{4}-\d{2}-\d{2}))?$/;

function plain(value: PropertyValue | null): string | number {
  const said = sayValue(value);
  return typeof said === "number" ? said : String(said);
}

interface Tried {
  had: string | number;
  text: string;
  first: string;
  wanted: readonly string[];
  things: readonly string[];
}

const comparisons: Record<Comparison, (tried: Tried) => boolean> = {
  contains: ({ text, first }) => text.includes(first),
  lacks: ({ text, first }) => !text.includes(first),
  exactly: ({ text, first }) => text === first,
  not: ({ text, first }) => text !== first,
  empty: ({ text }) => text === "",
  filled: ({ text }) => text !== "",
  any_of: ({ wanted, things }) => wanted.some((one) => things.includes(one)),
  none_of: ({ wanted, things }) => !wanted.some((one) => things.includes(one)),
  above: ({ had, first }) => had !== "" && Number(had) > Number(first),
  at_least: ({ had, first }) => had !== "" && Number(had) >= Number(first),
  below: ({ had, first }) => had !== "" && Number(had) < Number(first),
  at_most: ({ had, first }) => had !== "" && Number(had) <= Number(first),
  before: ({ text, first }) => text !== "" && text < first,
  after: ({ text, first }) => text > first,
  within: ({ text, first }) =>
    text !== "" && text >= first.slice(0, 10) && text <= first.slice(-10),
};

function tested({ is, value = "" }: RowTest, had: string | number, things: readonly string[]) {
  const wanted = (Array.isArray(value) ? value : [value]).map((one) => String(one).toLowerCase());
  const [first = ""] = wanted;
  return comparisons[is]({ had, text: String(had).toLowerCase(), first, wanted, things });
}

function idOf(database: Database, name: PropertyRef | undefined): PropertyId | undefined {
  return database.columns.find((column) => column.id === name || column.name === name)?.id;
}

function fits(database: Database, { row }: StoredRow, { filters, fits: how }: Setup): boolean {
  const one = (test: RowTest) => {
    const id = idOf(database, test.property);
    const value = id === undefined ? null : valueIn(row.values, id);
    const things = value === null ? [] : (thingsIn(value) ?? [String(sayValue(value))]);
    return tested(test, id === undefined ? row.title : plain(value), things);
  };
  return filters.length === 0 || (how === "all" ? filters.every(one) : filters.some(one));
}

function sortedBy(database: Database, { row }: StoredRow, sort: RowSort): Key {
  const id = idOf(database, sort.property);
  const column = database.columns.find((one) => one.id === id);
  const value = id === undefined ? null : valueIn(row.values, id);
  const had =
    id === undefined
      ? row.title
      : value?.kind === "select"
        ? (column?.options?.findIndex((option) => option.id === value.option.id) ?? -1)
        : plain(value);
  return [had === "" ? 1 : 0, had];
}

const keyOf = (database: Database, stored: StoredRow, sorts: readonly RowSort[]): Key => [
  ...sorts.flatMap((sort) => sortedBy(database, stored, sort)),
  stored.at,
];

function compare(one: Key, other: Key, sorts: readonly RowSort[]): number {
  for (const [at, mine] of one.entries()) {
    const theirs = other[at] ?? "";
    if (mine === theirs) continue;
    const isLess = typeof mine === typeof theirs ? mine < theirs : typeof mine === "number";
    // What has no value comes last, whichever the direction.
    const isTurned = at % 2 === 1 && sorts[(at - 1) / 2]?.direction === "descending";
    return isLess === isTurned ? 1 : -1;
  }
  return 0;
}

function cursor(key: Key): RowPlace {
  const text = [...new TextEncoder().encode(JSON.stringify(key))];
  const place = parseText(
    "RowPlace",
    text.map((byte) => byte.toString(16).padStart(2, "0")).join(""),
  );
  if (place === null) throw new Error("no place in a list");
  return place;
}

function readCursor(place: RowPlace): Key {
  const bytes = (place.match(/../g) ?? []).map((hex) => Number.parseInt(hex, 16));
  const key: unknown = JSON.parse(new TextDecoder().decode(new Uint8Array(bytes)));
  return (Array.isArray(key) ? key : []).filter(
    (part) => typeof part === "string" || typeof part === "number",
  );
}

function groupsOf(row: Row, by: PropertyId): GroupKey[] {
  const value = valueIn(row.values, by);
  if (value === null) return ["none"];
  if (value.kind === "checkbox") return [String(isTicked(value))];
  return [...(thingsIn(value) ?? [String(sayValue(value))])];
}

function headsOf(database: Database, by: PropertyId, rows: readonly StoredRow[]): RowsGroup[] {
  const column = database.columns.find(({ id }) => id === by);
  const count = (group: GroupKey) =>
    rows.filter(({ row }) => groupsOf(row, by).includes(group)).length;
  if (column?.kind === "checkbox") {
    return [false, true].map((value) => ({
      group: String(value),
      value,
      name: null,
      count: count(String(value)),
      next: null,
    }));
  }
  const named = new Map<string, string>((column?.options ?? []).map(({ id, name }) => [id, name]));
  for (const { row } of rows) {
    const value = valueIn(row.values, by);
    if (value?.kind !== "person") continue;
    for (const { user_id, display_name } of value.people) named.set(user_id, display_name);
  }
  return [
    ...[...named].map(([group, name]) => ({
      group,
      value: column?.kind === "person" ? [group] : group,
      name,
      count: count(group),
      next: null,
    })),
    { group: "none", value: "", name: null, count: count("none"), next: null },
  ];
}

const isShown = (row: Row, by: PropertyId, from = "", to = "9999"): boolean => {
  const [, first = "", last = first] = DATE.exec(plain(valueIn(row.values, by)).toString()) ?? [];
  return first !== "" && first <= to && (last || first) >= from;
};

/** The setup that a question means: that of its view, with what it says itself in its place. */
function setupOf(database: Database, asked: SearchRows): Setup {
  const plainView: Setup = {
    filters: [],
    fits: "all",
    sorts: [],
    group_by: null,
    date_property: null,
  };
  const view: Setup = database.views.find(({ id }) => id === asked.view_id) ?? plainView;
  const named = (said: string | undefined, kept: PropertyId | null) =>
    said === undefined ? kept : (idOf(database, said) ?? null);
  const isCalendar = asked.from !== undefined;
  return {
    filters: asked.filters ?? view.filters,
    fits: asked.fits ?? view.fits,
    sorts: asked.sorts ?? view.sorts,
    group_by: isCalendar ? null : named(asked.group_by, view.group_by),
    date_property: named(asked.date_property, view.date_property),
  };
}

/** One list, and how it is asked for. */
interface Listed {
  list: readonly StoredRow[];
  group: GroupKey | null;
  limit: number;
  key: (one: StoredRow) => Key;
  sorts: readonly RowSort[];
}

/** Those of the rows that are asked about by their ids, each with the one before it. */
function standing({ list, group }: Listed, ids: readonly PageId[]): Row[] {
  return list.flatMap(({ row }, at) => {
    if (!ids.includes(row.id)) return [];
    const before = list[at - 1]?.row.id;
    const place =
      before === undefined ? ({ position: "first" } as const) : { after_page_id: before };
    return [{ ...row, ...(group !== null && { group }), ...place }];
  });
}

/** The part of one list that is asked for, and where it goes on. */
function partOf(listed: Listed, { page_ids, after }: SearchRows): Pick<RowList, "items" | "next"> {
  if (page_ids !== undefined) return { items: standing(listed, page_ids), next: null };
  const { list, group, limit, key, sorts } = listed;
  const from = after === undefined ? null : readCursor(after);
  const rest = from === null ? list : list.filter((one) => compare(key(one), from, sorts) > 0);
  const part = rest.slice(0, limit);
  const last = part.at(-1);
  const next = last !== undefined && part.length < rest.length ? cursor(key(last)) : null;
  return { items: part.map(({ row }) => (group === null ? row : { ...row, group })), next };
}

/** Answers a question about rows. */
export function searchRows(
  database: Database,
  stored: readonly StoredRow[],
  asked: SearchRows,
): RowList {
  if (asked.page_ids !== undefined && (asked.limit ?? asked.after) !== undefined) {
    throw new Error("The server refuses `page_ids` together with a `limit` or an `after`.");
  }
  const setup = setupOf(database, asked);
  const { sorts, group_by: by, date_property: date } = setup;
  const key = (one: StoredRow) => keyOf(database, one, sorts);
  const isAsked = ({ row }: StoredRow) =>
    asked.from === undefined || (date !== null && isShown(row, date, asked.from, asked.to));
  const all = stored
    .filter((one) => fits(database, one, setup) && isAsked(one))
    .sort((one, other) => compare(key(one), key(other), sorts));
  const part = (group: GroupKey | null, limit: number) => {
    const list =
      group === null || by === null
        ? all
        : all.filter(({ row }) => groupsOf(row, by).includes(group));
    return { count: list.length, ...partOf({ list, group, limit, key, sorts }, asked) };
  };
  if (by === null) return part(null, asked.limit ?? 100);
  if (asked.group !== undefined) return part(asked.group, asked.limit ?? 100);
  const heads = headsOf(database, by, all);
  const parts = heads.map((head) => part(head.group, asked.limit ?? 25));
  return {
    count: all.length,
    groups: heads.map((head, at) => ({ ...head, next: parts[at]?.next ?? null })),
    items: parts.flatMap(({ items }) => items),
    next: null,
  };
}
