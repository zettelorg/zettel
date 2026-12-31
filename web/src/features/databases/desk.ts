import { today } from "@/api/days";
import { nodeOf } from "@/api/page-node";
import { type OfGroup, type RowSpot, sayMove, sayNewRow, valueAfter } from "@/api/rows";
import { asPageTitle } from "@/api/single-line";
import type {
  Database,
  GroupKey,
  NamedValue,
  PageId,
  PropertyId,
  Row,
  RowsGroup,
  SaidValue,
  SearchRows,
} from "@/api/types";
import { type CellAt, type Change, type ColumnId, TITLE, ValueWrites } from "@/features/properties";

import { byPage, inParts, newId, notMade, textOf, withValues } from "./desk-parts";
import { History, type Step, type Undone } from "./history";
import type { Requests } from "./requests";
import { RowNames } from "./row-names";
import { asWords, Sheet } from "./rows/sheet";
import type { Spot } from "./rows/shown";
import { Sender } from "./sender";
import { Group, type Landed, Steps } from "./steps";

/** Where a new row goes. */
export interface NewRowPlace {
  set: GroupKey;
  /** What it has from the start: the value of its group, or what the filters ask for. */
  values: readonly NamedValue[];
  said: Record<string, SaidValue>;
  spot: Spot;
}

const spotOf = (spot: Spot, after: PageId | null): RowSpot =>
  after !== null ? { to: "after", row: after } : { to: spot === "start" ? "first" : "last" };

/**
 * Everything that a person does to the rows of one database, whichever view they look at: each change is shown at once,
 * sent, and can be undone. One is made for each time that a database is opened, and goes on while it has something
 * that is not stored.
 */
export class Desk {
  readonly history: History;
  readonly writes: ValueWrites<Group>;
  readonly #requests: Requests;
  readonly #steps: Steps;
  readonly #sender: Sender;
  readonly #names: RowNames;
  /** The rows that have no page yet, by what they are called on the screen. */
  readonly #making = new Set<PageId>();
  /** The pages of the rows that were made here, by what the rows were called before there was one. */
  readonly #pages = new Map<PageId, PageId>();
  /** The last move of each row that is on its way, with what the row has of the property after it. */
  readonly #moving = new Map<PageId, { to?: PropertyId; now?: SaidValue }>();
  #moved: Promise<unknown> = Promise.resolve();
  /** What is on its way beside the values, or has a step for the undo still to come. */
  readonly #doing = new Set<Promise<unknown>>();
  /** What the columns were called that somebody has seen here, also those that are gone. */
  readonly #columns = new Map<ColumnId, string>();
  #sheets: readonly Sheet[] = [];
  #database: Database;

  constructor(database: Database, requests: Requests) {
    this.#database = database;
    this.#requests = requests;
    const hears = {
      landed: (page: PageId, answer: Landed) => this.#landed(page, answer),
      changed: (pages: readonly PageId[]) => this.changed(pages),
      placed: (page: PageId) => {
        for (const sheet of this.#sheets) void sheet.placeAnew(page);
      },
    };
    this.#names = new RowNames(requests.search);
    this.#steps = new Steps(requests, hears);
    this.#sender = new Sender(requests, this.#steps, hears.landed);
    this.writes = new ValueWrites<Group>(`rows.${database.id}`, database.id, {
      send: (changes, group) => this.#send(changes, group),
      look: (at) => this.#look(at),
      group: () => new Group(this.history.now()),
      pageOf: (id) => this.#pages.get(id) ?? id,
      isBack: async ({ page, row }) => {
        if (row === undefined) await this.#names.want(page);
        else this.#making.add(page);
      },
    });
    this.history = new History(() => this.#settled());
    this.now(database);
  }

  /** The columns can be others by now. */
  now(database: Database): void {
    this.#database = database;
    for (const { id, name } of database.columns) this.#columns.set(id, name);
  }

  /** Settles once all that the person has done is in the history. */
  async #settled(): Promise<void> {
    await this.writes.settled();
    while (this.#doing.size > 0) await Promise.allSettled(this.#doing);
  }

  #do<Answer>(doing: Promise<Answer>): Promise<Answer> {
    this.#doing.add(doing);
    const end = () => this.#doing.delete(doing);
    doing.then(end, end);
    return doing;
  }

  /** The rows that a question finds. Call `open` on the result, and what that gives at the end. */
  sheet(question: SearchRows, first: number | null = null): Sheet {
    // A tab can be open for days: "today" is the day on which the server is asked.
    const search = (asked: SearchRows) => this.#requests.search({ ...asked, today: today() });
    return new Sheet(question, search, this.writes, first);
  }

  /** The rows of a view are on the screen, and hear of what is changed here. */
  show(sheet: Sheet): () => void {
    const close = sheet.open();
    this.#sheets = [...this.#sheets, sheet];
    return () => {
      this.#sheets = this.#sheets.filter((one) => one !== sheet);
      // What was typed in its rows is still said with their names.
      const rows = sheet.rows.view();
      if (rows.status === "ready")
        for (const { id, title } of rows.rows.byId.values()) this.#names.note(id, title);
      close();
    };
  }

  pageOf(id: PageId): PageId | null {
    return this.#making.has(id) ? null : (this.#pages.get(id) ?? id);
  }

  /** What a column is called, for a sentence. */
  columnName(column: ColumnId): string {
    if (column === TITLE) return "Name";
    return this.#columns.get(column) ?? "a column";
  }

  titleOf(id: PageId): string {
    for (const sheet of this.#sheets) {
      const { rowOf } = sheet.view();
      const row = rowOf(id) ?? rowOf(this.#pages.get(id) ?? id);
      if (row !== undefined) return row.title || "Untitled";
    }
    if (this.#making.has(id)) return "a new row";
    const name = this.#names.of(this.#pages.get(id) ?? id);
    return name === undefined || name === "" ? "Untitled" : name;
  }

  /** The cell in which the name of a row is typed that is only made when it has one. */
  newCell(id: PageId, place: NewRowPlace): CellAt {
    const after = typeof place.spot === "object" ? this.pageOf(place.spot.after) : null;
    const row = { values: place.said, spot: spotOf(place.spot, after) };
    this.#making.add(id);
    return { page: id, column: TITLE, kind: "text", base: null, row };
  }

  /** Puts a new row on the screen, and makes a page for it. */
  add(sheet: Sheet, place: NewRowPlace, title: string, group?: Group): Added {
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
    sheet.fix({ id, page: null, set: place.set, goneFrom: null, spot: place.spot, row });
    const next = asWords(asPageTitle(title));
    const sent = this.writes.write({ ...this.newCell(id, place), next }, group);
    return { id, made: sent.then(() => this.pageOf(id)) };
  }

  /** What was typed in this database before it was left, and never stored. It is said, and stays until somebody has decided. */
  restore(): Promise<void> {
    return this.writes.restore();
  }

  /** The person gives up a value that is not stored, and with its name a row that was not made. */
  drop(change: Change, key?: string): void {
    this.writes.drop(change, key);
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

  /**
   * Takes a row into another group, or to another place, or both, as one change. Several are sent in the order in which
   * the person has made them, because each says what the row goes after.
   */
  async move(sheet: Sheet, id: PageId, { set, to, from, spot, isOrdered }: MoveTo): Promise<void> {
    const page = this.pageOf(id);
    const row = sheet.view().rowOf(id);
    if (page === null || row === undefined) return;
    const goneFrom = from !== null && from.group !== to?.group.group ? from.group : null;
    const into = to === null ? null : { ...to, seen: this.#seenBy(id, to) };
    const mine =
      into === null || from === null ? {} : { to: into.property.id, now: valueAfter(into, from) };
    const at = this.history.now();
    this.#moving.set(id, mine);
    sheet.fix({ id, page, set, goneFrom, spot, row, isMoving: true });
    const place = spotOf(spot, typeof spot === "object" ? this.pageOf(spot.after) : null);
    const send = () => this.#requests.move(page, sayMove(into, from, isOrdered ? place : null));
    const sent = this.#moved.then(send).then(({ was, values, title: name }) => {
      this.#landed(page, { title: name, values });
      if (was !== undefined)
        this.history.add(this.#steps.place(page, was, `the place of “${name || "Untitled"}”`), at);
    });
    this.#moved = sent.catch(() => undefined);
    try {
      await this.#do(sent);
      await sheet.rows.settled();
    } catch (error) {
      // It can be another row by now: the person sees what is there.
      this.changed([page]);
      throw error;
    } finally {
      if (this.#moving.get(id) === mine) {
        this.#moving.delete(id);
        sheet.release(id);
      }
    }
  }

  /** What a move replaces: what the person saw, or has made of it with a move that is still on its way. */
  #seenBy(id: PageId, to: OfGroup): SaidValue {
    const before = this.#moving.get(id);
    return before?.to === to.property.id && before.now !== undefined ? before.now : to.seen;
  }

  /**
   * Changes many cells and makes rows as one: a table that was pasted, or a range that was emptied. One undo takes it back.
   * The new rows are made one after the other, in their order.
   */
  changeMany(changes: readonly Change[], added: readonly NewRow[] = []): Promise<void> {
    return this.#do(this.#changeMany(changes, added));
  }

  async #changeMany(changes: readonly Change[], added: readonly NewRow[]): Promise<void> {
    const cells = changes.length + added.reduce((sum, { cells: count }) => sum + count, 0);
    const what = cells === 1 ? "1 cell" : `${cells} cells`;
    const group = new Group(this.history.now(), what);
    const titles = changes.filter(({ column }) => column === TITLE);
    const rows = [...byPage(changes.filter(({ column }) => column !== TITLE)).values()];
    await Promise.all([
      ...titles.map((change) => this.writes.write(change, group)),
      ...inParts(rows).map((part) => this.writes.writeMany(part.flat(), group)),
      ...added.map(({ sheet, place, title }) => this.add(sheet, place, title, group).made),
    ]);
    group.isOpen = false;
    const { steps, made } = group;
    const all = made.length === 0 ? steps : [...steps, this.#steps.trash(made, what)];
    if (all.length > 0) this.history.add(this.#steps.together(all, what), group.at);
  }

  /** Puts rows in the trash. Resolves with the way back, or with `null` if there was no page to put there. */
  trash(ids: readonly PageId[]): Promise<(() => Promise<Undone>) | null> {
    return this.#do(this.#trash(ids));
  }

  async #trash(ids: readonly PageId[]): Promise<(() => Promise<Undone>) | null> {
    const pages = ids.flatMap((id) => {
      const page = this.pageOf(id);
      if (page === null) this.drop({ ...this.newCell(id, nowhere), next: null });
      return page ?? [];
    });
    const [first] = ids;
    if (first === undefined || pages.length === 0) return null;
    const what = pages.length === 1 ? `“${this.titleOf(first)}”` : `${pages.length} rows`;
    const at = this.history.now();
    const { back, error } = await this.#steps.trash(pages, what).run();
    if (back !== null) this.history.add(back, at);
    if (error === null) this.gone(pages);
    if (error !== null) throw error instanceof Error ? error : new Error("not in the trash");
    return back === null ? null : () => this.history.undo(back);
  }

  /** These pages are others by now: whoever shows rows asks about them. */
  changed(pages: Iterable<PageId>): void {
    const all = [...pages];
    for (const sheet of this.#sheets) sheet.rows.changed(all);
  }

  /** These pages are no longer there, whoever took them away. */
  gone(pages: readonly PageId[]): void {
    // What somebody was writing there is still said with the name of its row.
    for (const page of pages) this.#names.note(page, this.titleOf(page));
    for (const sheet of this.#sheets) sheet.gone(pages);
    this.changed(pages);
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

  #look({ page, column, row }: CellAt) {
    // Nobody else can have written into a row that is not there.
    if (row !== undefined || this.#making.has(page)) return Promise.resolve(null);
    return this.#sender.look(this.#pages.get(page) ?? page, column);
  }

  async #send(changes: readonly Change[], group: Group | null): Promise<void> {
    const [first] = changes;
    if (first === undefined) return;
    if (this.#making.has(first.page)) {
      if (first.row === undefined) throw notMade();
      await this.#make(first, first.row, group);
      return;
    }
    const what = `${this.columnName(first.column)} of “${this.titleOf(first.page)}”`;
    const paged = changes.map((change) => ({
      ...change,
      page: this.#pages.get(change.page) ?? change.page,
    }));
    this.#keep(await this.#sender.send(paged, group?.what ?? what), group);
  }

  /** How to take a change back: by itself, or with the others that it was made with. */
  #keep(step: Step | null, group: Group | null): void {
    if (step === null) return;
    if (group?.isOpen === true) group.steps.push(step);
    else this.history.add(step, group?.at);
  }

  async #make(
    { page: id, ...change }: Change,
    { values, spot }: NonNullable<CellAt["row"]>,
    group: Group | null,
  ): Promise<void> {
    const made = await this.#requests.make(sayNewRow(textOf(change), values, spot));
    this.#making.delete(id);
    this.#pages.set(id, made.id);
    for (const sheet of this.#sheets) sheet.made(id, made.id);
    this.#landed(made.id, { title: made.title, values: made.values });
    if (group?.isOpen === true) group.made.push(made.id);
    else this.history.add(this.#steps.trash([made.id], `“${made.title || "Untitled"}”`), group?.at);
    // It goes to its place in the list once nobody writes in it.
    void this.writes.settled().then(async () => {
      for (const sheet of this.#sheets) {
        await sheet.rows.settled();
        sheet.release(id);
      }
    });
  }
}

/** For a row that is given up, wherever it was. */
const nowhere: NewRowPlace = { set: "", values: [], said: {}, spot: "end" };

/** A row that many cells are pasted into. */
export interface NewRow {
  sheet: Sheet;
  place: NewRowPlace;
  title: string;
  /** How many cells it has. */
  cells: number;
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
  /** The list in which it is from now on. */
  set: GroupKey;
  /** The group that it goes into, or `null` where it stays in the list that it is in. */
  to: OfGroup | null;
  from: RowsGroup | null;
  spot: Spot;
  /** Whether the order of the list is the one that people give it by hand. */
  isOrdered: boolean;
}
