import { describe, expect, it, onTestFinished, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { PageId, RowList, SearchRows } from "@/api/types";
import { testId } from "@/test/ids";
import { random } from "@/test/random";

import { searchRows, type StoredRow } from "@/test/databases/search";
import {
  aDatabase,
  amount,
  aRow,
  aView,
  doing,
  done,
  inOption,
  named,
  points,
  status,
  todo,
} from "@/test/databases/things";
import { RowsStore } from "./store";

interface Flight {
  asked: SearchRows;
  answer: RowList | null;
  settle: (list: RowList) => void;
}

const ROWS = 26;
const anAnswer = () => searchRows(aDatabase({ views: [aView(1)] }), [], {});

/**
 * A server on which others write, with a network in between: an answer is made at one moment and arrives at another,
 * and what has changed is told whenever it likes. The server gives few rows at a time, so that lists have many parts.
 */
class World {
  readonly next: () => number;
  readonly rows = new Map<PageId, StoredRow>();
  readonly events: PageId[] = [];
  readonly store: RowsStore;
  readonly database;
  flight: Flight | null = null;
  asked = 0;

  constructor(seed: number, view: SearchRows, most: number) {
    this.next = random(seed);
    this.database = aDatabase({ views: [aView(1)] });
    for (let n = 1; n <= ROWS; n += 1) if (this.next() < 0.7) this.write(n);
    this.events.length = 0;
    this.store = new RowsStore((which) => {
      this.asked += 1;
      const limit = Math.min(which.limit ?? most, most);
      const asked = { ...view, ...which, ...(which.page_ids === undefined && { limit }) };
      return new Promise((settle) => {
        expect(this.flight, "one question at a time").toBeNull();
        this.flight = { asked, answer: null, settle };
      });
    });
  }

  pick<T>(items: readonly T[]): T | undefined {
    return items[Math.floor(this.next() * items.length)];
  }

  /** Somebody makes a row, gives it other values, moves it by hand, or puts it in the trash. */
  write(n: number): void {
    const row = aRow(n);
    if (this.rows.has(row.id) && this.next() < 0.25) this.rows.delete(row.id);
    else {
      const option = this.pick([todo, doing, done, null]) ?? null;
      const values = named({
        [status.id]: option === null ? null : inOption(option),
        [points.id]: this.next() < 0.2 ? null : amount(Math.floor(this.next() * 6)),
      });
      const at = this.rows.get(row.id)?.at;
      const stays = at !== undefined && this.next() < 0.6;
      this.rows.set(row.id, { row: { ...row, values }, at: stays ? at : this.next() });
    }
    this.events.push(row.id);
  }

  search = (asked: SearchRows) => searchRows(this.database, [...this.rows.values()], asked);

  /** The request on its way goes one step further: the server reads, or the answer arrives. */
  async step(): Promise<void> {
    const { flight } = this;
    if (flight === null) return;
    if (flight.answer === null) flight.answer = this.search(flight.asked);
    else {
      this.flight = null;
      flight.settle(flight.answer);
      for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
    }
  }

  tell(): void {
    const some = this.events.splice(0, 1 + Math.floor(this.next() * this.events.length));
    if (some.length > 0) this.store.changed(some);
  }

  /** What is on the screen: every row once in its list, and nothing that has no row. */
  check(): void {
    const state = this.store.view();
    if (state.status !== "ready") return;
    for (const { order } of state.rows.sets) {
      expect(new Set(order).size, "no row twice").toBe(order.length);
      expect(order.every((id) => state.rows.byId.has(id))).toBe(true);
    }
  }

  /** Somebody looks at a row further down in one of the lists. */
  look(): void {
    const state = this.store.view();
    const set = state.status === "ready" ? this.pick(state.rows.sets) : undefined;
    if (set !== undefined) this.store.want(set.key, Math.floor(this.next() * ROWS));
  }

  /** One thing happens, whatever it is. */
  async turn(): Promise<void> {
    const dice = this.next();
    if (dice < 0.25) this.write(1 + Math.floor(this.next() * ROWS));
    else if (dice < 0.45) this.tell();
    else if (dice < 0.5) this.store.reload();
    else if (dice < 0.6) this.look();
    else await this.step();
    this.check();
  }

  /** Once everything is told and answered: what is on the screen is what there is. */
  checkAll(view: SearchRows): void {
    const state = this.store.view();
    if (state.status !== "ready") throw new Error("nothing was read");
    const truth = this.search({ ...view, limit: 1000 });
    for (const set of state.rows.sets) {
      const all = truth.items.filter(({ group = "" }) => group === set.key).map(({ id }) => id);
      expect(set.order, `set ${set.key}`).toEqual(all.slice(0, set.order.length));
      expect(set.count).toBe(all.length);
      if (set.rest.is === "all") expect(set.order.length).toBe(all.length);
      const values = set.order.map((id) => state.rows.byId.get(id)?.values);
      expect(values).toEqual(set.order.map((id) => this.rows.get(id)?.row.values));
    }
  }

  async rest(): Promise<void> {
    this.tell();
    while (this.events.length > 0) this.tell();
    while (this.flight !== null) await this.step();
  }
}

const orders: Record<string, SearchRows> = {
  "by hand": {},
  "by a number": { sorts: [{ property: points.id, direction: "ascending" }] },
  "by a number, the largest first, of some": {
    sorts: [{ property: points.id, direction: "descending" }],
    filters: [{ property: status.id, is: "any_of", value: [todo.id, doing.id] }],
  },
  "in groups": { group_by: status.id },
  "in groups by a number": {
    group_by: status.id,
    sorts: [{ property: points.id, direction: "ascending" }],
  },
};

describe.each(Object.entries(orders))("rows %s, while others write", (_name, view) => {
  it.each(Array.from({ length: 60 }, (_, seed) => seed + 1))(
    "shows each once and leaves none out, seed %i",
    async (seed) => {
      const world = new World(seed, view, 4);
      const close = world.store.open();
      for (let turn = 0; turn < 120; turn += 1) await world.turn();
      await world.rest();
      world.checkAll(view);
      close();
    },
  );
});

describe("a store of rows", () => {
  const body = { code: "bad_request", message: "no", field: null, made: null } as const;

  it("asks again when the server had no turn for it, as soon as that says", async () => {
    vi.useFakeTimers();
    onTestFinished(() => void vi.useRealTimers());
    const early = new ApiError(429, "too many", { ...body, code: "rate_limited" }, 7);
    const answers = [() => Promise.reject(early), () => Promise.resolve(anAnswer())];
    const ask = vi.fn(() => answers.shift()?.() ?? Promise.resolve(anAnswer()));
    const store = new RowsStore(ask);
    const close = store.open();
    const done = vi.fn();
    void store.settled().then(done);
    await vi.advanceTimersByTimeAsync(6900);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(done).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(200);
    expect(ask).toHaveBeenCalledTimes(2);
    expect(store.view().status).toBe("ready");
    expect(done).toHaveBeenCalledTimes(1);
    close();
  });

  it("keeps nobody waiting for rows that the server refuses", async () => {
    const store = new RowsStore(() => Promise.reject(new ApiError(400, "no", body)));
    const close = store.open();
    await store.settled();
    expect(store.view().status).toBe("failed");
    // Nor whoever comes after that.
    await store.settled();
    close();
  });

  it("keeps nobody waiting once it is closed, whether they came before or after that", async () => {
    // No answer ever comes.
    const store = new RowsStore(() => new Promise(() => undefined));
    const close = store.open();
    const before = store.settled();
    close();
    store.reload();
    await Promise.all([before, store.settled()]);
    expect(store.view().status).toBe("loading");
  });

  it("asks again when it is opened once more after a question that failed while it was closed", async () => {
    const asked: ((isGiven: boolean) => void)[] = [];
    const store = new RowsStore(
      () =>
        new Promise((resolve, reject) =>
          asked.push((isGiven) => {
            if (isGiven) resolve(anAnswer());
            else reject(new TypeError("fetch failed"));
          }),
        ),
    );
    store.open()();
    asked[0]?.(false);
    for (let turn = 0; turn < 10; turn += 1) await Promise.resolve();
    const close = store.open();
    asked[1]?.(true);
    await vi.waitFor(() => expect(store.view().status).toBe("ready"));
    close();
  });

  it("asks anew after a refusal if that was wanted meanwhile, and not otherwise", async () => {
    const body = { code: "bad_request", message: "no such group", field: "group", made: null };
    const refused = new ApiError(400, "no such group", { ...body, code: "bad_request" });
    const asked: ((isGiven: boolean) => void)[] = [];
    const store = new RowsStore(
      () =>
        new Promise((resolve, reject) =>
          asked.push((isGiven) => {
            if (isGiven) resolve(searchRows(aDatabase({ views: [aView(1)] }), [], {}));
            else reject(refused);
          }),
        ),
    );
    const close = store.open();
    asked[0]?.(false);
    await vi.waitFor(() => expect(store.view().status).toBe("failed"));
    expect(asked).toHaveLength(1);
    store.reload();
    store.reload();
    asked[1]?.(false);
    await vi.waitFor(() => expect(asked).toHaveLength(3));
    asked[2]?.(true);
    await vi.waitFor(() => expect(store.view().status).toBe("ready"));
    close();
  });

  it("keeps what was written here over an answer that is older", async () => {
    const world = new World(3, {}, 10);
    world.store.open();
    await world.rest();
    const id = world.search({}).items[0]?.id ?? testId("PageId", 1);
    world.store.changed([id]);
    await world.step();
    const values = named({ [points.id]: amount(99) });
    const stored = world.rows.get(id);
    if (stored !== undefined) world.rows.set(id, { ...stored, row: { ...stored.row, values } });
    world.store.put(id, (row) => ({ ...row, values }));
    await world.step();
    const shown = () => {
      const state = world.store.view();
      return state.status === "ready" ? state.rows.byId.get(id)?.values : null;
    };
    expect(shown()).toEqual(values);
    await world.rest();
    expect(shown()).toEqual(values);
  });
});
