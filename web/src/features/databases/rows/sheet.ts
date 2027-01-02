import type { GroupKey, PageId, PropertyValue, Row, RowList, SearchRows } from "@/api/types";
import { valueIn } from "@/api/values";
import { cellOf, type ColumnId, TITLE, type ValueWrites } from "@/features/properties";

import type { Rows } from "./model";
import { type Fixed, isLonger, shownSets, type ShownSet } from "./shown";
import { RowsStore } from "./store";

/** What a view shows now. It is another object after each change, and the functions in it read that state. */
export interface SheetView {
  state: { is: "loading" } | { is: "failed"; error: unknown } | { is: "ready"; behind: boolean };
  sets: readonly ShownSet[];
  /** How many rows the view has in all, on the server. */
  count: number;
  rowOf: (id: PageId) => Row | undefined;
  /** What is in a cell, with what the person has just written there. */
  valueOf: (id: PageId, column: ColumnId) => PropertyValue | null;
}

/** Text as a value: how a title stands among the others. */
export const asWords = (text: string): PropertyValue | null =>
  text === "" ? null : { kind: "text", text };

const empty = {
  sets: [],
  count: 0,
  rowOf: () => undefined,
  valueOf: () => null,
};

/**
 * The rows of one view as they are drawn: what the server says (`RowsStore`), over it what the person has written and is on
 * its way (`ValueWrites`), and the rows that stay where the person has them (`Fixed`).
 */
/** Where the values are that were written here and are not stored yet. */
type Shows = Pick<ValueWrites, "subscribe" | "view">;

export class Sheet {
  readonly rows: RowsStore;
  readonly #writes: Shows;
  #question: SearchRows;
  readonly #listeners = new Set<() => void>();
  #fixed: readonly Fixed[] = [];
  /** The one that the person is in, which stays until they are in another one. */
  #held: { id: PageId; set: GroupKey } | null = null;
  #isFrozen = false;
  #view: SheetView = { ...empty, state: { is: "loading" } };

  constructor(
    question: SearchRows,
    search: (asked: SearchRows) => Promise<RowList>,
    writes: Shows,
    first: number | null = null,
  ) {
    this.#question = question;
    this.rows = new RowsStore((which) => search({ ...this.#question, ...which }), first);
    this.#writes = writes;
  }

  /** Asks for other rows. Those that are shown stay until the new ones are there. */
  turn(question: SearchRows): void {
    this.#question = question;
    this.rows.reload();
  }

  open(): () => void {
    const update = () => this.#update();
    const stops = [this.rows.subscribe(update), this.#writes.subscribe(update), this.rows.open()];
    return () => {
      for (const stop of stops) stop();
    };
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  readonly view = (): SheetView => this.#view;

  /** The page of a row, or `null` for one that is still being made. */
  pageOf(id: PageId): PageId | null {
    const fixed = this.#fixed.find((one) => one.id === id);
    return fixed === undefined ? id : fixed.page;
  }

  /** What a page is called on the screen. */
  #nameOf(page: PageId): PageId {
    return this.#fixed.find((one) => one.page === page)?.id ?? page;
  }

  /**
   * Reads a list as far as this place. Resolves with whether the rows are there, with all that others have told of since:
   * not if the view is left meanwhile.
   */
  async read(set: GroupKey, index: number): Promise<boolean> {
    this.rows.want(set, index);
    const isRead = () => {
      if (this.rows.isClosed()) return false;
      const state = this.rows.view();
      if (state.status === "loading") return null;
      if (state.status === "failed" || state.behind) return false;
      const list = state.rows.sets.find(({ key }) => key === set);
      if (list === undefined) return false;
      return list.rest.is === "all" || list.order.length > index ? true : null;
    };
    const isHere = await this.#until(isRead);
    if (!isHere) return false;
    // A row can be gone of which the server has not been asked yet.
    const isAway = this.#until(() => (isRead() === false ? false : null));
    return Promise.race([this.rows.settled().then(() => isRead() === true), isAway]);
  }

  /** The first answer that is not `null`, now or after something has changed. */
  #until(answer: () => boolean | null): Promise<boolean> {
    return new Promise((resolve) => {
      let stop: () => void = () => undefined;
      const look = () => {
        const now = answer();
        if (now === null) return;
        stop();
        resolve(now);
      };
      stop = this.rows.subscribe(look);
      look();
    });
  }

  /** While something is dragged, nothing moves under it. What has changed meanwhile is there when it is let go. */
  freeze(isFrozen: boolean): void {
    this.#isFrozen = isFrozen;
    if (!isFrozen) this.#update();
  }

  /** The person is in this row now: it stays where it is, and the one that they were in before goes to its place. */
  hold(id: PageId | null, set: GroupKey): void {
    const before = this.#held;
    if (before?.id === id && before.set === set) return;
    this.#held = id === null ? null : { id, set };
    let fixed = this.#fixed.filter(
      (one) => one.id !== before?.id || one.page === null || one.isMoving === true,
    );
    const row = id === null ? undefined : this.#view.rowOf(id);
    if (id !== null && row !== undefined && !fixed.some((one) => one.id === id)) {
      fixed = [...fixed, { id, page: id, set, goneFrom: [], spot: "start", row }];
    }
    this.#fixed = fixed;
    this.#update();
  }

  /** Puts a row in a place, until it is let go with `release`. */
  fix(one: Fixed): void {
    const before = this.#fixed.find(({ id }) => id === one.id);
    // The list of the move before this one has the row until the server has answered to that.
    const left = before?.isMoving === true ? before.goneFrom : [];
    const goneFrom = [...left, ...one.goneFrom].filter((set) => set !== one.set);
    this.#fixed = [...this.#fixed.filter(({ id }) => id !== one.id), { ...one, goneFrom }];
    this.#update(one.id);
  }

  /** The page of a row that was made is there. The row keeps its place while the person is in it. */
  made(id: PageId, page: PageId): void {
    this.#fixed = this.#fixed.map((one) => (one.id === id ? { ...one, page } : one));
    this.#update();
  }

  /** These pages are gone: nobody is in their rows any more. */
  gone(pages: readonly PageId[]): void {
    const isGone = ({ id, page }: Fixed) => pages.some((one) => one === page || one === id);
    if (!this.#fixed.some(isGone)) return;
    this.#fixed = this.#fixed.filter((one) => !isGone(one));
    this.#update();
  }

  release(id: PageId): void {
    if (this.#held?.id === id) {
      this.#fixed = this.#fixed.map((one) => (one.id === id ? { ...one, isMoving: false } : one));
      return;
    }
    this.#fixed = this.#fixed.filter((one) => one.id !== id);
    this.#update();
  }

  /**
   * Somebody has just taken back where a row was put. It goes to the place that the server has for it, and so does the row that
   * they are in: it would stay beside its neighbours of before, and nothing would be seen of the undo.
   */
  async placeAnew(page: PageId): Promise<void> {
    await this.rows.settled();
    const held = this.#held;
    const isFree = ({ id, page: of, isMoving }: Fixed) =>
      id === of && isMoving !== true && (id === page || id === held?.id);
    if (!this.#fixed.some(isFree)) return;
    const wasHeld = this.#fixed.some((one) => isFree(one) && one.id === held?.id);
    this.#fixed = this.#fixed.filter((one) => !isFree(one));
    if (wasHeld) this.#held = null;
    this.#update();
    if (!wasHeld || held === null) return;
    const set = this.#view.sets.find(({ ids }) => ids.includes(held.id));
    if (set !== undefined) this.hold(held.id, set.key);
  }

  /** The server has other values of a page, or another title, as the answer to a change of this browser. */
  landed(page: PageId, change: (row: Row) => Row): void {
    this.#fixed = this.#fixed.map((one) =>
      one.page === page || one.id === page ? { ...one, row: change(one.row) } : one,
    );
    this.rows.put(page, change);
    this.rows.changed([page]);
    this.#update();
  }

  #update(placed: PageId | null = null): void {
    const state = this.rows.view();
    if (this.#isFrozen && state.status !== "ready") return;
    if (state.status !== "ready") {
      const now =
        state.status === "failed"
          ? ({ is: "failed", error: state.error } as const)
          : ({ is: "loading" } as const);
      this.#say({ ...this.#view, state: now });
      return;
    }
    const { rows, behind } = state;
    const sets = shownSets(rows, this.#fixed, this.#view.sets, placed);
    // Whoever drags a row far down gets there by rows that are read meanwhile.
    if (this.#isFrozen && !isLonger(this.#view.sets, sets)) return;
    const rowOf = this.#reader(rows);
    this.#say({
      state: { is: "ready", behind },
      sets,
      count: rows.count,
      rowOf,
      valueOf: this.#valueReader(rowOf),
    });
  }

  /** Finds a row by what it is called on the screen, as it is now. */
  #reader({ byId }: Rows): SheetView["rowOf"] {
    const fixed = new Map(this.#fixed.map((one) => [one.id, one]));
    return (id) => {
      const one = fixed.get(id);
      const page = one === undefined ? id : one.page;
      return (page === null ? undefined : byId.get(page)) ?? one?.row;
    };
  }

  /** Finds a value, with what was just written there in the place of what the server has said. */
  #valueReader(rowOf: SheetView["rowOf"]): SheetView["valueOf"] {
    const { pending } = this.#writes.view();
    const written = (id: PageId, column: ColumnId) => {
      // A row that was made here has another name on the screen than its page, and either can be written under.
      const cells = [id, this.pageOf(id) ?? id, this.#nameOf(id)].map((name) =>
        cellOf(name, column),
      );
      return cells.map((cell) => pending.get(cell)).find((value) => value !== undefined);
    };
    return (id, column) => {
      const mine = pending.size === 0 ? undefined : written(id, column);
      if (mine !== undefined) return mine;
      const row = rowOf(id);
      if (row === undefined) return null;
      return column === TITLE ? asWords(row.title) : valueIn(row.values, column);
    };
  }

  #say(view: SheetView): void {
    this.#view = view;
    for (const listener of [...this.#listeners]) listener();
  }
}
