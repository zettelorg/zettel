import type {
  ChangeValues,
  Database,
  DeletedOption,
  NamedValue,
  Page,
  PageId,
  Property,
  PropertyId,
  PropertyOption,
  PropertyValue,
  Row,
  RowPage,
  SaidValue,
  SearchRows,
  View,
} from "@/api/types";
import { readDay } from "@/api/days";
import { isTicked, sameValue, sayValue, thingsIn, valueIn } from "@/api/values";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aPage, W } from "@/test/workspace";

import { searchRows, type StoredRow } from "./search";
import { aDatabase, aRow, tasks } from "./things";

const D = `${W}/databases/{page_id}`;
const P = `${W}/pages/{page_id}`;
const O = `${W}/properties/{property_id}`;

/** Ana, Ben and Cy, whom a request can name. */
export const people = [
  { user_id: testId("UserId", 1), display_name: "Ana" },
  { user_id: testId("UserId", 2), display_name: "Ben" },
  { user_id: testId("UserId", 3), display_name: "Cy" },
];

type Reader = (said: SaidValue, property: Property) => PropertyValue | null;

const thingsOf = (said: SaidValue) => (Array.isArray(said) ? said : [String(said)]);
const optionsOf = (said: SaidValue, { options = [] }: Property) =>
  options.filter(({ id, name }) => thingsOf(said).some((one) => one === id || one === name));

const readers: Record<Property["kind"], Reader> = {
  text: (said) => ({ kind: "text", text: String(said) }),
  url: (said) => ({ kind: "url", url: String(said) }),
  number: (said) => ({ kind: "number", number: Number(said) }),
  checkbox: (said) => ({ kind: "checkbox", ticked: said === true }),
  date: (said) => {
    const [day, last = null] = String(said).split("/");
    return { kind: "date", ...asDays(day, last) };
  },
  select: (said, property) => {
    const [option] = optionsOf(said, property);
    return option === undefined ? null : { kind: "select", option };
  },
  multi_select: (said, property) => ({ kind: "multi_select", options: optionsOf(said, property) }),
  person: (said) => ({
    kind: "person",
    people: people.filter(({ user_id }) => thingsOf(said).includes(user_id)),
  }),
  tags: () => null,
  relation: () => null,
};

/** What a request says of a value, as the server stores it. */
function readSaid(property: Property, said: SaidValue): PropertyValue | null {
  const isNothing = said === "" || (Array.isArray(said) && said.length === 0);
  return isNothing ? null : readers[property.kind](said, property);
}

/** A box without a value is one that is not ticked. */
const isOff = (value: PropertyValue | null, said: SaidValue) => said === false && !isTicked(value);

/** One change of a value as the server refuses it. */
class Refused extends Error {}

/**
 * A database as a server keeps it, for tests of the screens: rows with values, that can be asked for, changed, moved and
 * made. `is` changes something as somebody else would. What the tests say on the socket afterwards is theirs.
 */
export class DatabaseServer {
  database: Database;
  readonly rows = new Map<PageId, StoredRow>();
  readonly #trashed = new Map<PageId, StoredRow>();
  #made = 500;
  /** How long the searches take: until this settles. */
  hold: Promise<void> = Promise.resolve();
  deletedOptions: DeletedOption[] = [];

  constructor(rows: readonly Row[], changes: Partial<Database> = {}) {
    this.database = aDatabase(changes);
    for (const [at, row] of rows.entries()) this.rows.set(row.id, { row, at: at + 1 });
  }

  /** The pages for the tree of the app: the database alone, as the real server lists it. */
  get pages(): Page[] {
    return [aPage({ ...tasks, title: this.database.title, level: this.database.level })];
  }

  search = (asked: SearchRows) => searchRows(this.database, [...this.rows.values()], asked);

  titles = (asked: SearchRows = {}): string[] =>
    this.search({ limit: 1000, ...asked }).items.map(({ title }) => title);

  row(id: PageId): Row {
    const stored = this.rows.get(id);
    if (stored === undefined) throw new Error("no such row");
    return stored.row;
  }

  /** Changes a row, as anybody does. */
  is(id: PageId, change: Partial<Row>, at?: number): void {
    const stored = this.rows.get(id);
    if (stored === undefined) throw new Error("no such row");
    this.rows.set(id, { row: { ...stored.row, ...change }, at: at ?? stored.at });
  }

  setValue(id: PageId, property: Property, value: PropertyValue | null): void {
    const { values } = this.row(id);
    const named = { property_id: property.id, name: property.name, value };
    const others = values.filter(({ property_id }) => property_id !== property.id);
    this.is(id, { values: value === null ? others : [...others, named] });
  }

  /** The same for a row that is there. The screens say of each value that they replace which one that is, and what goes without is a mistake. */
  #replace(id: PageId, body: ChangeValues) {
    const unsaid = Object.keys(body.values ?? {}).filter(
      (name) => !(name in (body.expected ?? {})),
    );
    if (unsaid.length > 0)
      throw new Error(`replaced, whatever anybody has put there: ${unsaid.join()}`);
    return this.#change(id, body);
  }

  /** What a request makes of the values of a row, with what there was. Nothing is stored if any of it is refused. */
  #change(id: PageId, { values = {}, add = {}, remove = {}, expected = {} }: ChangeValues) {
    const { columns } = this.database;
    const names = new Set([values, add, remove].flatMap((said) => Object.keys(said)));
    const was: Required<Pick<ChangeValues, "values" | "expected">> = { values: {}, expected: {} };
    const now: NamedValue[] = [];
    for (const name of names) {
      const property = columns.find((column) => column.id === name || column.name === name);
      if (property === undefined) throw new Refused("no such property");
      const before = valueIn(this.row(id).values, property.id);
      const next = readSaid(property, saidNow(before, values[name], add[name], remove[name]));
      const wanted = expected[name];
      const isExpected =
        wanted === undefined ||
        sameValue(before, readSaid(property, wanted)) ||
        isOff(before, wanted);
      if (!isExpected && !sameValue(before, next)) throw new Refused("changed");
      was.values[property.id] = sayValue(before);
      was.expected[property.id] = sayValue(next);
      now.push({ property_id: property.id, name: property.name, value: next });
    }
    return { now, was };
  }

  #property(id: PropertyId): Property {
    const property = this.database.columns.find((column) => column.id === id);
    if (property === undefined) throw new Error("no such property");
    return property;
  }

  #setOptions(id: PropertyId, change: (options: PropertyOption[]) => PropertyOption[]): void {
    const columns = this.database.columns.map((column) =>
      column.id === id ? { ...column, options: change(column.options ?? []) } : column,
    );
    this.database = { ...this.database, columns };
  }

  #store(id: PageId, now: readonly NamedValue[]): void {
    for (const { property_id, value } of now) {
      const property = this.database.columns.find((column) => column.id === property_id);
      if (property !== undefined) this.setValue(id, property, value);
    }
  }

  #placeAfter(after: PageId | undefined, position: "first" | "last" | undefined): number {
    const all = [...this.rows.values()].map(({ at }) => at).sort((a, b) => a - b);
    if (after === undefined) {
      return position === "first" ? (all[0] ?? 1) - 1 : (all.at(-1) ?? 0) + 1;
    }
    const at = this.rows.get(after)?.at ?? 0;
    return (at + (all.find((other) => other > at) ?? at + 2)) / 2;
  }

  #pageOf = (id: PageId): RowPage => ({ ...aPage(this.row(id)), values: this.row(id).values });

  #changeView(id: View["id"], body: object): View {
    const view = this.database.views.find((one) => one.id === id);
    if (view === undefined) throw new Error("no such view");
    this.#made += 1;
    const said = Object.fromEntries(
      Object.entries(body)
        .filter(([name]) => name !== "expected_version")
        .map(([name, value]: [string, unknown]) => [name, value === "" ? null : value]),
    );
    const next: View = { ...view, ...said, version: testId("ViewVersion", this.#made) };
    this.database = {
      ...this.database,
      views: this.database.views.map((one) => (one.id === id ? next : one)),
    };
    return next;
  }

  readonly handlers: MockHandlers = {
    [`GET ${D}`]: () => this.database,
    [`POST ${D}/search`]: async ({ body }) => {
      const answer = this.search(body);
      await this.hold;
      return answer;
    },
    // The tree asks for pages that have changed. No reading of it has the rows of a database.
    [`GET ${W}/pages`]: () => listOf([]),
    [`GET ${W}/properties`]: () => ({ items: [], next: null, deleted: [] }),
    [`GET ${P}/properties`]: ({ path }) => {
      const row = this.rows.get(path.page_id)?.row;
      if (row === undefined) return listOf([]);
      return listOf(
        this.database.columns.map((column) => ({
          ...column,
          value: valueIn(row.values, column.id),
        })),
      );
    },
    [`PATCH ${P}/properties`]: ({ path, body }) => {
      try {
        const { now, was } = this.#replace(path.page_id, body);
        this.#store(path.page_id, now);
        return { id: path.page_id, values: now, was };
      } catch (error) {
        if (!(error instanceof Refused)) throw error;
        return apiFailure("value_changed", { message: error.message });
      }
    },
    [`PATCH ${D}/rows`]: ({ body }) => {
      let changes;
      try {
        changes = body.rows.map(({ page_id, ...cells }) => ({
          page_id,
          ...this.#replace(page_id, cells),
        }));
      } catch (error) {
        if (!(error instanceof Refused)) throw error;
        return apiFailure("value_changed", { message: error.message });
      }
      for (const { page_id, now } of changes) this.#store(page_id, now);
      return {
        rows: changes.map(({ page_id: id, now: values }) => ({ id, values })),
        was: { rows: changes.map(({ page_id, was }) => ({ page_id, ...was })) },
      };
    },
    [`POST ${D}/rows`]: ({ body }) => {
      this.#made += 1;
      const row = { ...aRow(this.#made), title: body.title };
      this.rows.set(row.id, { row, at: this.#placeAfter(body.after_page_id, body.position) });
      this.#store(row.id, this.#change(row.id, { values: body.values ?? {} }).now);
      return this.#pageOf(row.id);
    },
    [`PATCH ${D}/rows/{row_page_id}`]: ({ path, body }) => {
      const id = path.row_page_id;
      const { now, was } = this.#replace(id, body);
      this.#store(id, now);
      if (body.after_page_id === undefined && body.position === undefined) {
        return { ...this.#pageOf(id), was };
      }
      const order = [...this.rows].sort(([, one], [, other]) => one.at - other.at);
      const [before] = order[order.findIndex(([page]) => page === id) - 1] ?? [];
      const place =
        before === undefined ? ({ position: "first" } as const) : { after_page_id: before };
      this.is(id, {}, this.#placeAfter(body.after_page_id, body.position));
      return { ...this.#pageOf(id), was: { ...was, ...place } };
    },
    [`POST ${W}/pages/move`]: ({ body }) => {
      const order = [...this.rows].sort(([, one], [, other]) => one.at - other.at);
      const pages = order.map(([page]) => page);
      const were = pages.filter((page) => body.page_ids.includes(page));
      // Once for all that stood together.
      const was = were
        .filter((page, at) => pages.indexOf(page) !== pages.indexOf(were[at - 1] ?? page) + 1)
        .map((first) => {
          const from = pages.indexOf(first);
          const end = pages.findIndex((page, at) => at > from && !were.includes(page));
          const before = pages[from - 1];
          const place =
            before === undefined ? { position: "first" as const } : { after_page_id: before };
          const page_ids = pages.slice(from, end < 0 ? undefined : end);
          return {
            page_ids,
            parent_page_id: this.database.id,
            ...place,
          };
        });
      let { after_page_id, position } = body;
      for (const page of body.page_ids) {
        this.is(page, {}, this.#placeAfter(after_page_id, position));
        after_page_id = page;
        position = undefined;
      }
      return { now: [], went_along: [], readers: [], was };
    },
    [`PATCH ${P}`]: ({ path, body }) => {
      const id = path.page_id;
      const before = this.row(id).title;
      if (body.expected_titles?.includes(before) === false) {
        return apiFailure("title_changed", { message: "another title" });
      }
      const title = body.title ?? before;
      this.is(id, { title });
      const page = aPage(this.row(id));
      return title === before
        ? page
        : { ...page, was: { title: before, expected_titles: [title] } };
    },
    [`GET ${P}`]: ({ path }) => {
      const page = this.pages.find(({ id }) => id === path.page_id);
      return page ?? aPage(this.row(path.page_id));
    },
    [`PATCH ${D}/views/{view_id}`]: ({ path, body }) => {
      const view = this.database.views.find(({ id }) => id === path.view_id);
      if (body.expected_version !== undefined && body.expected_version !== view?.version) {
        return apiFailure("value_changed", { message: "another view" });
      }
      return { view: this.#changeView(path.view_id, body) };
    },
    [`POST ${W}/trash`]: ({ body }) => {
      for (const id of body.page_ids) {
        const stored = this.rows.get(id);
        if (stored !== undefined) this.#trashed.set(id, stored);
        this.rows.delete(id);
      }
      return { pages: [], went_along: [] };
    },
    [`POST ${W}/pages/restore`]: ({ body }) => {
      for (const id of body.page_ids) {
        const stored = this.#trashed.get(id);
        if (stored !== undefined) this.rows.set(id, stored);
      }
      return { now: [], went_along: [], readers: [], was: [] };
    },
    [`GET ${O}`]: ({ path }) => ({
      ...this.#property(path.property_id),
      deleted_options: this.deletedOptions,
    }),
    [`POST ${O}/options`]: ({ path, body }) => {
      this.#made += 1;
      const option = {
        id: testId("OptionId", this.#made),
        name: body.name,
        color: "blue",
      } as const;
      this.#setOptions(path.property_id, (options) => [...options, option]);
      return option;
    },
    [`DELETE ${O}/options/{option_id}`]: ({ path }) => {
      const { options = [] } = this.#property(path.property_id);
      const gone = options.filter(({ id }) => id === path.option_id);
      const at = testTime("2026-12-22T10:00:00Z");
      this.deletedOptions = gone.map((option) => ({ ...option, deleted_at: at, goes_at: at }));
      this.#setOptions(path.property_id, (all) => all.filter(({ id }) => id !== path.option_id));
      return null;
    },
    [`POST ${O}/options/{option_id}/restore`]: ({ path }) => {
      const found = this.deletedOptions.find(({ id }) => id === path.option_id);
      if (found === undefined) return apiFailure("not_found");
      const { id, name, color } = found;
      this.deletedOptions = [];
      this.#setOptions(path.property_id, (options) => [...options, { id, name, color }]);
      return { id, name, color };
    },
  };
}

function asDays(day = "", last: string | null) {
  const [first, end] = [day, last].map((one) => (one === null ? null : readDay(one)));
  if (first == null) throw new Refused("no day");
  return { day: first, last_day: end ?? null };
}

/** The whole value that a change leaves, whichever way it says it. */
function saidNow(
  before: PropertyValue | null,
  whole: SaidValue | undefined,
  add: SaidValue | undefined,
  remove: SaidValue | undefined,
): SaidValue {
  if (whole !== undefined) return whole;
  const list = (said: SaidValue | undefined) =>
    said === undefined ? [] : Array.isArray(said) ? said : [String(said)];
  const had = before === null ? [] : [...(thingsIn(before) ?? [])];
  const gone = list(remove);
  return [...new Set([...had.filter((id) => !gone.includes(id)), ...list(add)])];
}
