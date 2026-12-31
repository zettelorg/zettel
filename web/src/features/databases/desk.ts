import { parseId } from "@/api/boundary";
import { nodeOf } from "@/api/page-node";
import { sayMove, sayNewRow, type OfGroup, type RowSpot } from "@/api/rows";
import { asPageTitle } from "@/api/single-line";
import type {
  Database,
  GroupKey,
  NamedValue,
  PageId,
  Row,
  RowsGroup,
  SaidValue,
  SearchRows,
} from "@/api/types";
import { type CellChange, sayAnyway, sayCells, sayRow, valueIn } from "@/api/values";
import {
  type Change,
  type ColumnId,
  leftIn,
  plainText,
  TITLE,
  ValueWrites,
} from "@/features/properties";

import { byPage, newId, notMade, textOf, withValues } from "./desk-parts";
import { History, type Step } from "./history";
import type { Requests } from "./requests";
import { asWords, Sheet } from "./rows/sheet";
import type { Spot } from "./rows/shown";
import { type Landed, Steps } from "./steps";

/** The most rows that one request changes. */
const TOGETHER = 100;

/** What a row that is being made has beside its title. */
interface Making {
  values: Record<string, SaidValue>;
  spot: RowSpot;
}

/** Where a new row goes. */
export interface NewRowPlace {
  set: GroupKey;
  /** What it has from the start: the value of its group, or what the filters ask for. */
  values: readonly NamedValue[];
  said: Record<string, SaidValue>;
  spot: Spot;
}

/**
 * Everything that a person does to the rows of one database, whichever view they look at: each change is shown at once,
 * sent, and can be undone. One is made for each time that a database is opened.
 */
export class Desk {
  readonly history = new History();
  readonly writes: ValueWrites;
  readonly #requests: Requests;
  readonly #steps: Steps;
  readonly #making = new Map<PageId, Making>();
  /** The pages of the rows that were made here, by what the rows were called before there was one. */
  readonly #pages = new Map<PageId, PageId>();
  #sheets: readonly Sheet[] = [];
  #database: Database;

  constructor(database: Database, requests: Requests) {
    this.#database = database;
    this.#requests = requests;
    this.#steps = new Steps(requests, {
      landed: (page, answer) => this.#landed(page, answer),
      changed: (pages) => this.changed(pages),
    });
    this.writes = new ValueWrites(database.id, {
      send: (change, how) => this.#send(change, how),
      look: (page, column) => this.#look(page, column),
    });
  }

  /** The columns can be others by now. */
  now(database: Database): void {
    this.#database = database;
  }

  /** The rows that a question finds. Call `open` on the result, and what that gives at the end. */
  sheet(question: SearchRows, first: number | null = null): Sheet {
    return new Sheet(question, (asked) => this.#requests.search(asked), this.writes, first);
  }

  /** The rows of a view are on the screen, and hear of what is changed here. */
  show(sheet: Sheet): () => void {
    const close = sheet.open();
    this.#sheets = [...this.#sheets, sheet];
    return () => {
      this.#sheets = this.#sheets.filter((one) => one !== sheet);
      close();
    };
  }

  pageOf(id: PageId): PageId | null {
    return this.#making.has(id) ? null : (this.#pages.get(id) ?? id);
  }

  /** What a column is called, for a sentence. */
  columnName(column: ColumnId): string {
    if (column === TITLE) return "Name";
    return this.#database.columns.find(({ id }) => id === column)?.name ?? "a column";
  }

  titleOf(id: PageId): string {
    for (const sheet of this.#sheets) {
      const row = sheet.view().rowOf(id);
      if (row !== undefined) return row.title || "Untitled";
    }
    return "a new row";
  }

  /** Puts a new row on the screen, and makes a page for it once it has a name, or at once with `title`. */
  add(sheet: Sheet, place: NewRowPlace, title: string): Added {
    const id = newId();
    const row: Row = {
      ...nodeOf(this.#database),
      id,
      title: "",
      kind: "page",
      icon: null,
      parent_page_id: this.#database.id,
      space_id: null,
      other_names: [],
      sort_key: null,
      values: [...place.values],
    };
    const after = typeof place.spot === "object" ? this.pageOf(place.spot.after) : null;
    const spot: RowSpot =
      after !== null
        ? { to: "after", row: after }
        : { to: place.spot === "start" ? "first" : "last" };
    this.#making.set(id, { values: place.said, spot });
    sheet.fix({ id, page: null, set: place.set, goneFrom: null, spot: place.spot, row });
    const sent = this.writes.write(
      { page: id, column: TITLE, kind: "text", base: null, next: asWords(asPageTitle(title)) },
      "anyway",
    );
    return { id, made: sent.then(() => this.pageOf(id)) };
  }

  /** What was typed in this database before it was left, and never stored. It is said, beside what is there now. */
  async restore(): Promise<void> {
    for (const left of this.writes.leftBehind()) await this.#restore(left);
  }

  async #restore({ cell, typed }: { cell: string; typed: string }): Promise<void> {
    const [first = "", last = ""] = cell.split(":");
    const page = parseId("PageId", first);
    const asked = page === null ? null : await this.#requests.search({ page_ids: [page] });
    const row = asked?.items[0];
    this.writes.typing(cell, null);
    if (row === undefined) {
      // It was the name of a row that was never made.
      if (page === null || last === TITLE) this.#remake(typed);
      return;
    }
    const base =
      last === TITLE
        ? asWords(row.title)
        : (row.values.find(({ property_id }) => property_id === last)?.value ?? null);
    const column =
      last === TITLE ? TITLE : this.#database.columns.find(({ id }) => id === last)?.id;
    if (column === undefined || plainText(base) === typed) return;
    this.writes.hold(...leftIn(this.#database, { page: row.id, column, base }, typed));
  }

  #remake(typed: string): void {
    const id = newId();
    this.#making.set(id, { values: {}, spot: { to: "last" } });
    const change: Change = {
      page: id,
      column: TITLE,
      kind: "text",
      base: null,
      next: asWords(asPageTitle(typed)),
    };
    this.writes.hold(change, { is: "left" });
  }

  /** The person gives up a value that is not stored, and with its name a row that was not made. */
  drop(change: Change): void {
    this.writes.drop(change);
    if (change.column === TITLE) this.giveUp(change.page);
  }

  /** Takes a row off the screen that was never made. */
  giveUp(id: PageId): void {
    if (!this.#making.delete(id)) return;
    for (const sheet of this.#sheets) {
      sheet.hold(null, "");
      sheet.release(id);
    }
  }

  /** Takes a card into another group, or to another place, or both, as one change. */
  async move(sheet: Sheet, id: PageId, { to, from, spot, isOrdered }: MoveTo): Promise<void> {
    const page = this.pageOf(id);
    const row = sheet.view().rowOf(id);
    if (page === null || row === undefined) return;
    const goneFrom = from !== null && from.group !== to?.group.group ? from.group : null;
    sheet.fix({ id, page, set: to?.group.group ?? "", goneFrom, spot, row });
    const after = typeof spot === "object" ? this.pageOf(spot.after) : null;
    const place: RowSpot =
      after !== null ? { to: "after", row: after } : { to: spot === "end" ? "last" : "first" };
    try {
      const { was, values, title } = await this.#requests.move(
        page,
        sayMove(to, from, isOrdered ? place : null),
      );
      this.#landed(page, { title, values });
      if (was !== undefined)
        this.history.add(this.#steps.place(page, was, `the place of “${title || "Untitled"}”`));
      await sheet.rows.settled();
    } finally {
      sheet.release(id);
    }
  }

  /** Changes many cells as one: a table that was pasted, or a range that was emptied. One undo takes it back. */
  async changeMany(changes: readonly Change[]): Promise<void> {
    const steps: Step[] = [];
    const keep = (step: Step | null) => {
      if (step !== null) steps.push(step);
    };
    const what = `${changes.length} cells`;
    const titles = changes.filter(({ column }) => column === TITLE);
    const rows = [...byPage(changes.filter(({ column }) => column !== TITLE)).values()];
    const parts = Array.from({ length: Math.ceil(rows.length / TOGETHER) }, (_, at) =>
      rows.slice(at * TOGETHER, (at + 1) * TOGETHER).flat(),
    );
    await Promise.all([
      ...titles.map((change) =>
        this.writes.writeMany([change], async () =>
          keep(await this.#rename(change, "careful", what)),
        ),
      ),
      ...parts.map((part) =>
        this.writes.writeMany(part, async () => keep(await this.#sendMany(part, what))),
      ),
    ]);
    if (steps.length > 0) this.history.add(this.#steps.together(steps, what));
  }

  /** Puts a row in the trash. Undo brings it back. */
  async trash(id: PageId): Promise<void> {
    const page = this.pageOf(id);
    if (page === null) {
      this.giveUp(id);
      return;
    }
    const step = await this.#steps.trash(page, `“${this.titleOf(id)}”`).run();
    if (step !== null) this.history.add(step);
  }

  /** These pages are others by now: whoever shows rows asks about them. */
  changed(pages: Iterable<PageId>): void {
    const all = [...pages];
    for (const sheet of this.#sheets) sheet.rows.changed(all);
  }

  reload(): void {
    for (const sheet of this.#sheets) sheet.rows.reload();
  }

  #landed(page: PageId, { title, values }: Landed): void {
    for (const sheet of this.#sheets) {
      sheet.landed(page, (row) => ({
        ...row,
        ...(title !== undefined && { title }),
        ...(values !== undefined && { values: withValues(row.values, values) }),
      }));
    }
  }

  async #look(id: PageId, column: ColumnId) {
    const page = this.pageOf(id) ?? id;
    if (column === TITLE) {
      const { title } = await this.#requests.page(page);
      this.#landed(page, { title });
      return asWords(title);
    }
    const { items } = await this.#requests.values(page);
    const values = items.map(({ id: property_id, name, value }) => ({ property_id, name, value }));
    this.#landed(page, { values });
    return valueIn(values, column);
  }

  async #send(change: Change, how: "careful" | "anyway"): Promise<void> {
    if (this.#making.has(change.page)) {
      if (change.column !== TITLE) throw notMade();
      await this.#make(change);
      return;
    }
    const what = `${this.columnName(change.column)} of “${this.titleOf(change.page)}”`;
    const step =
      change.column === TITLE
        ? await this.#rename(change, how, what)
        : await this.#change({ ...change, property: change.column }, how, what);
    if (step !== null) this.history.add(step);
  }

  async #change(
    cell: CellChange & Pick<Change, "page">,
    how: "careful" | "anyway",
    what: string,
  ): Promise<Step | null> {
    const page = this.pageOf(cell.page) ?? cell.page;
    const say = how === "careful" ? sayCells : sayAnyway;
    const { values, was } = await this.#requests.change(page, say([cell]));
    this.#landed(page, { values });
    return was === undefined ? null : this.#steps.values(page, was, what);
  }

  async #make(change: Change): Promise<void> {
    const making = this.#making.get(change.page);
    if (making === undefined) return;
    const made = await this.#requests.make(sayNewRow(textOf(change), making.values, making.spot));
    this.#making.delete(change.page);
    this.#pages.set(change.page, made.id);
    for (const sheet of this.#sheets) sheet.made(change.page, made.id);
    this.#landed(made.id, { title: made.title, values: made.values });
    this.history.add(this.#steps.trash(made.id, `“${made.title || "Untitled"}”`));
  }

  async #rename(change: Change, how: "careful" | "anyway", what: string): Promise<Step | null> {
    const page = this.pageOf(change.page) ?? change.page;
    const before = change.base?.kind === "text" ? change.base.text : "";
    const { title, was } = await this.#requests.edit(page, {
      title: asPageTitle(textOf(change)),
      ...(how === "careful" && { expected_titles: [before] }),
    });
    this.#landed(page, { title });
    return was === undefined ? null : this.#steps.title(page, was, what);
  }

  async #sendMany(changes: readonly Change[], what: string): Promise<Step | null> {
    const rows = [...byPage(changes)].map(([page, cells]) =>
      sayRow(
        this.pageOf(page) ?? page,
        sayCells(
          cells.flatMap(({ column, ...cell }) =>
            column === TITLE ? [] : [{ ...cell, property: column }],
          ),
        ),
      ),
    );
    const answer = await this.#requests.changeMany({ rows });
    for (const { id, values } of answer.rows) this.#landed(id, { values });
    return answer.was === undefined ? null : this.#steps.rows(answer.was, what);
  }
}

/** A row that is being made. */
export interface Added {
  /** What it is called on the screen meanwhile. */
  id: PageId;
  /** Its page, once there is one. `null`: it could not be made, which is said. */
  made: Promise<PageId | null>;
}

/** Where a row was dragged. */
export interface MoveTo {
  /** The group that it goes into, or `null` for a list without groups. */
  to: OfGroup | null;
  from: RowsGroup | null;
  spot: Spot;
  /** Whether the order of the list is the one that people give it by hand. */
  isOrdered: boolean;
}
