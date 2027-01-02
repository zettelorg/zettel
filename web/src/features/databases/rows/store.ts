import type { GroupKey, PageId, Row, RowList, SearchRows } from "@/api/types";
import { ApiError, behaviourOf, errorCode } from "@/api/errors";
import { limits } from "@/api/limits";
import { backoff } from "@/lib/backoff";

import { ALL, asksAbout, firstRows, patched, withPart, withRow, type Rows } from "./model";

/** What one question adds to those of the view: which rows, or which part of them. */
export type Which = Pick<SearchRows, "group" | "after" | "limit" | "page_ids">;

export type AskRows = (which: Which) => Promise<RowList>;

export type RowsState =
  | { status: "loading" }
  | { status: "failed"; error: unknown }
  /** `behind`: the last question got no answer, so that what is shown may be old. It is asked again by itself. */
  | { status: "ready"; rows: Rows; behind: boolean };

/** How many rows a table asks for at first, and at least with each further question. */
export const PART = 100;
/** The most that the server gives at once. */
const MOST = 1000;
/** So often it is asked where a row stands whose neighbours nobody has told of, before all of it is read anew. */
const ROUNDS = 5;

/** What there is to do. One thing is done after the other, so that each answer is newer than the one before it. */
interface Todo {
  /** Everything is read anew, as many rows as there are. */
  all: boolean;
  sets: Set<GroupKey>;
  changed: Set<PageId>;
  /** How far down somebody looks, by the set. */
  wanted: Map<GroupKey, number>;
}

const nothing = (): Todo => ({
  all: false,
  sets: new Set(),
  changed: new Set(),
  wanted: new Map(),
});

/**
 * The rows of one view, read part by part and kept current. **One question is on its way at a time.** So each answer is
 * newer than what is here, and a row that changes while a part is on its way is asked about after that part has
 * arrived. That is why no row is here twice, and none is missing, however many people write meanwhile.
 */
export class RowsStore {
  readonly #ask: AskRows;
  readonly #first: number | null;
  readonly #listeners = new Set<() => void>();
  #state: RowsState = { status: "loading" };
  #todo: Todo = { ...nothing(), all: true };
  #isAsking = false;
  /** Nobody looks at it: it asks nothing, and nobody waits for it. */
  #isClosed = true;
  /** The server has said no to the last question, and nothing has asked another one since. */
  #isRefused = false;
  #rounds = 0;
  #failures = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Rows that got other values here while a question was on its way: its answer can be older. */
  readonly #written = new Set<PageId>();
  /** Who waits until everything that is known to have changed is in its place. */
  #waiting: (() => void)[] = [];

  /** `first`: how many rows are read at first, where that is not left to the server. */
  constructor(ask: AskRows, first: number | null = null) {
    this.#ask = ask;
    this.#first = first;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  readonly view = (): RowsState => this.#state;

  /** Begins to ask. The result ends it for good. */
  open(): () => void {
    this.#isClosed = false;
    this.#go();
    return () => {
      this.#isClosed = true;
      clearTimeout(this.#timer);
      this.#letGo();
      // Whoever waits for a row hears that none comes any more.
      this.#tell();
    };
  }

  /** Some pages have changed. Any page can be a row by now, and only the server knows which ones are. */
  changed(ids: Iterable<PageId>): void {
    for (const id of ids) this.#todo.changed.add(id);
    this.#go();
  }

  /** Anything can be different. What is shown stays until all of it is there anew. */
  reload(): void {
    this.#todo.all = true;
    this.#go();
  }

  /** Somebody looks at the row at this place of a set, or is about to. */
  want(key: GroupKey, index: number): void {
    const wanted = Math.max(this.#todo.wanted.get(key) ?? 0, index);
    this.#todo.wanted.set(key, wanted);
    if (this.#isMissing(key, wanted)) this.#go();
  }

  /** What the server has answered to a change of this browser. Where the row goes is asked for as well. */
  put(id: PageId, change: (row: Row) => Row): void {
    if (this.#state.status !== "ready") return;
    if (this.#isAsking) this.#written.add(id);
    this.#set({ ...this.#state, rows: withRow(this.#state.rows, id, change) });
  }

  isClosed(): boolean {
    return this.#isClosed;
  }

  /** Settles once nothing that has changed is left to ask about, or nobody asks any more. */
  settled(): Promise<void> {
    if (this.#isClosed || !this.#isBusy()) return Promise.resolve();
    return new Promise((resolve) => this.#waiting.push(resolve));
  }

  #letGo(): void {
    for (const done of this.#waiting.splice(0)) done();
  }

  #isBusy(): boolean {
    const { all, sets, changed } = this.#todo;
    if (this.#isRefused) return false;
    return this.#isAsking || all || sets.size > 0 || changed.size > 0;
  }

  #isMissing(key: GroupKey, index: number): boolean {
    if (this.#state.status !== "ready") return false;
    const set = this.#state.rows.sets.find((one) => one.key === key);
    return set?.rest.is === "more" && index >= set.order.length;
  }

  #set(state: RowsState): void {
    this.#state = state;
    this.#tell();
  }

  #tell(): void {
    for (const listener of [...this.#listeners]) listener();
  }

  #go(): void {
    if (this.#isAsking || this.#isClosed) return;
    const step = this.#next();
    if (step === null) {
      this.#letGo();
      return;
    }
    clearTimeout(this.#timer);
    this.#isAsking = true;
    this.#isRefused = false;
    void step().then(
      () => this.#answered(),
      (error: unknown) => this.#failed(error),
    );
  }

  #answered(): void {
    this.#isAsking = false;
    this.#failures = 0;
    // Its values are those that were written, and it is asked about once more.
    for (const id of this.#written) this.#todo.changed.add(id);
    this.#written.clear();
    if (this.#state.status === "ready" && this.#state.behind)
      this.#set({ ...this.#state, behind: false });
    this.#go();
  }

  #failed(error: unknown): void {
    this.#isAsking = false;
    if (this.#isClosed) {
      // For whoever opens it again: what was asked for is not there.
      this.#todo.all = true;
      return;
    }
    // The server has no turn for it now, and did not look at it.
    const isEarly = errorCode(error) === "rate_limited";
    const isLost = isEarly || behaviourOf(error) === "toast";
    // What is on the screen stays there, and is asked for again. A refusal is no matter of time.
    if (this.#state.status === "ready" && isLost) this.#set({ ...this.#state, behind: true });
    else this.#set({ status: "failed", error });
    // Somebody has asked for everything since, by another question maybe: the refusal says nothing about that one.
    const isAsked = this.#todo.all;
    this.#todo.all = true;
    if (!isLost) {
      if (isAsked) this.#go();
      else {
        // Nothing more comes by itself, so nobody waits for it.
        this.#isRefused = true;
        this.#letGo();
      }
      return;
    }
    const asked = error instanceof ApiError ? (error.retryAfter ?? 0) * 1000 : 0;
    this.#timer = setTimeout(() => this.#go(), Math.max(asked, backoff(this.#failures)));
    this.#failures += 1;
  }

  /** The next thing to do, taken off the list, or `null` when there is nothing. */
  #next(): (() => Promise<void>) | null {
    const todo = this.#todo;
    if (todo.all || this.#state.status !== "ready") {
      if (!todo.all) return null;
      this.#todo = { ...nothing(), wanted: todo.wanted };
      this.#rounds = 0;
      return () => this.#readAll();
    }
    const { rows } = this.#state;
    if (todo.changed.size > 0) return this.#lookingUp(rows);
    const [key] = todo.sets;
    if (key !== undefined) {
      todo.sets.delete(key);
      return () => this.#readAgain(key);
    }
    this.#rounds = 0;
    const wanted = [...todo.wanted].find(([set, index]) => this.#isMissing(set, index));
    return wanted === undefined ? null : () => this.#readMore(...wanted);
  }

  #lookingUp(rows: Rows): () => Promise<void> {
    const { changed } = this.#todo;
    this.#todo.changed = new Set();
    this.#rounds += 1;
    const asked = asksAbout(rows, changed);
    // More than the server takes at once, or neighbours that lead to no end.
    if (asked.length > limits.several_pages || this.#rounds > ROUNDS) {
      this.#rounds = 0;
      return () => this.#readAll();
    }
    return async () => {
      const answer = await this.#ask({ page_ids: asked });
      const { again, reload, rows: now } = patched(rows, changed, answer);
      for (const id of again) this.#todo.changed.add(id);
      for (const key of reload) this.#todo.sets.add(key);
      this.#show(now);
    };
  }

  /** Shows rows that were asked for, with the values that were written here since then. */
  #show(rows: Rows): void {
    const mine = this.#state.status === "ready" ? this.#state.rows.byId : new Map<PageId, Row>();
    let now = rows;
    for (const id of this.#written) {
      const written = mine.get(id);
      if (written === undefined) continue;
      const { title, values } = written;
      now = withRow(now, id, (row) => ({ ...row, title, values }));
    }
    this.#set({ status: "ready", rows: now, behind: false });
  }

  /** Reads on in a set until `count` rows of it are here, or all. */
  async #fill(rows: Rows, key: GroupKey, count: number): Promise<Rows> {
    let now = rows;
    for (;;) {
      const set = now.sets.find((one) => one.key === key);
      if (set?.rest.is !== "more" || set.order.length >= count) return now;
      const { after } = set.rest;
      const limit = Math.min(MOST, Math.max(PART, count - set.order.length));
      const part = await this.#ask({
        ...(key !== ALL && { group: key }),
        ...(after !== null && { after }),
        limit,
      });
      now = withPart(now, key, part);
    }
  }

  /** Reads everything anew, as far as it was here, and puts it in the place of the old in one step. */
  async #readAll(): Promise<void> {
    const before = this.#state.status === "ready" ? this.#state.rows : null;
    const had = new Map(before?.sets.map(({ key, order }) => [key, order.length]));
    // Of each group the server says how many it gives at first.
    const isOneList = had.has(ALL);
    const limit = isOneList
      ? Math.min(MOST, Math.max(PART, had.get(ALL) ?? 0, this.#first ?? 0))
      : this.#first;
    const answer = await this.#ask(limit === null ? {} : { limit });
    let rows = firstRows(answer);
    for (const { key } of rows.sets) rows = await this.#fill(rows, key, had.get(key) ?? 0);
    this.#show(rows);
  }

  /** The same for one set, of which all the others know nothing. */
  async #readAgain(key: GroupKey): Promise<void> {
    if (this.#state.status !== "ready") return;
    const { rows } = this.#state;
    const set = rows.sets.find((one) => one.key === key);
    if (set === undefined) return;
    const empty: Rows = {
      ...rows,
      sets: rows.sets.map((one) =>
        one.key === key ? { ...one, order: [], rest: { is: "more", after: null } } : one,
      ),
    };
    const now = await this.#fill(empty, key, Math.max(1, set.order.length));
    this.#show(now);
  }

  async #readMore(key: GroupKey, index: number): Promise<void> {
    if (this.#state.status !== "ready") return;
    const rows = await this.#fill(this.#state.rows, key, index + 1);
    this.#show(rows);
  }
}
