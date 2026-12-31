import { afterEach, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { PageId, PropertyId, PropertyValue } from "@/api/types";
import { onto, sameValue, thingsIn } from "@/api/values";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { fakeLocks } from "@/test/locks";
import { random } from "@/test/random";

import type { CellAt, Change } from "./change";
import type { ValueWrites } from "./writes";

// Every tab of this test loads the code anew. What draws is none of its business.
vi.mock("@/editor", () => ({ holdWork: () => undefined }));
vi.mock("@/ui", () => ({ showToast: () => "" }));

afterEach(() => vi.resetModules());

const pages = [1, 2, 3].map((n) => testId("PageId", n));
const note = testId("PropertyId", 11);
const areas = testId("PropertyId", 12);
const options = [1, 2, 3, 4, 5].map((n) => ({
  id: testId("OptionId", n),
  name: n === 3 ? "Salt, pepper" : `Option ${n}`,
  color: "blue" as const,
}));

const refused = (code: "value_changed" | "forbidden") =>
  new ApiError(409, code, { code, message: "no", field: null, made: null });
const words = (text: string): PropertyValue => ({ kind: "text", text });
const nameOf = (page: PageId, column: string) => `${page}:${column}`;
const holds = (value: PropertyValue | null, id: string) =>
  value !== null && (thingsIn(value)?.includes(id) ?? false);

/** Something that a person has written, and that must not vanish without a word. */
interface Written {
  tab: Tab;
  cell: string;
  /** The text, or the option that was put in. */
  what: string;
  isOption: boolean;
}

type Outcome = "ok" | "refuse" | "lost before" | "lost after";

interface Asked {
  /** What the server does with it, now. */
  settle: (how: Outcome) => void;
}

interface Tab {
  writes: ValueWrites<object>;
  /** The tab is gone, however it went: nothing of it runs any more. */
  die: () => Promise<void>;
  isAlive: boolean;
}

/** A server, a network that loses answers, and tabs in which one person writes while others do as well. */
class World {
  readonly next: () => number;
  readonly server = new Map<string, PropertyValue | null>();
  /** Every value that was ever stored in a cell. */
  readonly stored = new Map<string, (PropertyValue | null)[]>();
  readonly asked: Asked[] = [];
  readonly tabs: Tab[] = [];
  owed: Written[] = [];
  #texts = 0;

  constructor(seed: number) {
    this.next = random(seed);
  }

  pick<T>(all: readonly T[]): T {
    const one = all[Math.floor(this.next() * all.length)];
    if (one === undefined) throw new Error("nothing to pick from");
    return one;
  }

  #store(cell: string, value: PropertyValue | null): void {
    this.server.set(cell, value);
    this.stored.set(cell, [...(this.stored.get(cell) ?? []), value]);
  }

  /** All of these, or none, each only over what it says that it replaces. */
  #apply(changes: readonly Change[]): void {
    const now = changes.map((change) => {
      const cell = nameOf(change.page, change.column);
      const there = this.server.get(cell) ?? null;
      const isTaken = change.kind === "text" && !sameValue(there, change.base);
      if (isTaken) throw refused("value_changed");
      return [cell, onto(there, change)] as const;
    });
    for (const [cell, value] of now) this.#store(cell, value);
  }

  #answer(changes: readonly Change[], how: Outcome): void {
    if (how === "refuse") throw refused("forbidden");
    if (how !== "lost before") this.#apply(changes);
    if (how !== "ok") throw new TypeError("fetch failed");
  }

  #send(changes: readonly Change[]): Promise<void> {
    const { promise, resolve, reject } = deferred();
    const asked: Asked = {
      settle: (how) => {
        this.asked.splice(this.asked.indexOf(asked), 1);
        try {
          this.#answer(changes, how);
          resolve();
        } catch (error) {
          reject(error instanceof Error ? error : new Error("no error"));
        }
      },
    };
    this.asked.push(asked);
    return promise;
  }

  async open(): Promise<Tab> {
    vi.resetModules();
    const { ValueWrites: Writes } = await import("./writes");
    const { runErasers } = await import("@/lib/erasers");
    const writes = new Writes<object>("rows.1", testId("PageId", 9), {
      send: (changes) => this.#send(changes),
      look: ({ page, column }) => Promise.resolve(this.server.get(nameOf(page, column)) ?? null),
    });
    writes.subscribe(() => undefined);
    const tab: Tab = {
      writes,
      isAlive: true,
      die: async () => {
        tab.isAlive = false;
        await runErasers();
      },
    };
    this.tabs.push(tab);
    // It goes on for as long as another tab is there that may leave something.
    void writes.restore();
    return tab;
  }

  /** What stands in a cell on the screen of a tab. */
  #shown({ writes }: Tab, page: PageId, column: PropertyId): PropertyValue | null {
    const cell = nameOf(page, column);
    const pending = writes.view().pending.get(cell);
    return pending === undefined ? (this.server.get(cell) ?? null) : pending;
  }

  #text(tab: Tab, page: PageId): Change {
    this.#texts += 1;
    const next = words(`text ${this.#texts}`);
    return { page, column: note, kind: "text", base: this.#shown(tab, page, note), next };
  }

  #press(tab: Tab, page: PageId): Change {
    const base = this.#shown(tab, page, areas);
    const option = this.pick(options);
    const had = base?.kind === "multi_select" ? base.options : [];
    const rest = had.filter(({ id }) => id !== option.id);
    const now = rest.length < had.length ? rest : [...had, option];
    const next = now.length === 0 ? null : ({ kind: "multi_select", options: now } as const);
    return { page, column: areas, kind: "multi_select", base, next };
  }

  /** Whether a tab shows a value somewhere that is not stored. */
  isKept(tab: Tab, { cell, what, isOption }: Written): boolean {
    const { pending, unsaved } = tab.writes.view();
    const here = [
      pending.get(cell) ?? null,
      ...unsaved.flatMap(({ change }) =>
        nameOf(change.page, change.column) === cell ? [change.next] : [],
      ),
    ];
    return here.some((value) => (isOption ? holds(value, what) : sameValue(value, words(what))));
  }

  /** Somebody has written over what their own tab showed in the cell, or has given it up: they have seen it. */
  #lets(tab: Tab, cell: string, isMeant: (one: Written) => boolean = () => true): void {
    this.owed = this.owed.filter(
      (one) => one.cell !== cell || !isMeant(one) || !(one.tab === tab || this.isKept(tab, one)),
    );
  }

  /** The person has made something of a cell. */
  #owe(tab: Tab, { page, column, base, next }: Change): void {
    const cell = nameOf(page, column);
    if (next?.kind === "text") {
      this.#lets(tab, cell);
      this.owed.push({ tab, cell, what: next.text, isOption: false });
      return;
    }
    for (const { id } of options) {
      if (holds(base, id) && !holds(next, id)) this.#lets(tab, cell, ({ what }) => what === id);
      if (!holds(base, id) && holds(next, id))
        this.owed.push({ tab, cell, what: id, isOption: true });
    }
  }

  write(tab: Tab): void {
    const page = this.pick(pages);
    const change = this.next() < 0.5 ? this.#text(tab, page) : this.#press(tab, page);
    this.#owe(tab, change);
    void tab.writes.write(change);
  }

  paste(tab: Tab): void {
    const changes = pages.flatMap((page) => [this.#text(tab, page), this.#press(tab, page)]);
    for (const change of changes) this.#owe(tab, change);
    void tab.writes.writeMany(changes, {});
  }

  /** Types in a cell. The field stays open, or is given up. */
  type(tab: Tab): void {
    const page = this.pick(pages);
    const { next, ...at } = this.#text(tab, page);
    const cell = nameOf(page, note);
    const isTyped = (one: Written) => one.what.startsWith("typed ");
    if (next?.kind !== "text") return;
    const typed = `typed ${next.text}`;
    const field: CellAt = at;
    tab.writes.typing(field, typed);
    this.owed = this.owed.filter((one) => one.tab !== tab || one.cell !== cell || !isTyped(one));
    if (this.next() < 0.3) tab.writes.typing(field, null);
    else this.owed.push({ tab, cell, what: typed, isOption: false });
  }

  decide(tab: Tab): void {
    const { unsaved } = tab.writes.view();
    if (unsaved.length === 0) return;
    const { change } = this.pick(unsaved);
    if (this.next() < 0.6) void tab.writes.again(change);
    else {
      this.#lets(tab, nameOf(change.page, change.column));
      tab.writes.drop(change);
    }
  }

  /** Somebody else writes, or this person takes something back: the server has another value than the screen. */
  others(): void {
    const page = this.pick(pages);
    if (this.next() < 0.5) this.#store(nameOf(page, note), words("theirs"));
    else this.#store(nameOf(page, areas), null);
  }

  /** The server answers one of the requests that wait, or its answer gets lost. */
  answer(): void {
    if (this.asked.length > 0) this.pick(this.asked).settle(this.pick(outcomes));
  }

  async rest(): Promise<void> {
    // Whatever goes on by itself goes on until it waits for the server.
    for (let turn = 0; turn < 40; turn += 1) await Promise.resolve();
  }

  /** What is neither stored, nor on its way, nor shown. */
  async missing(): Promise<Written[]> {
    while (this.asked.length > 0) {
      this.asked[0]?.settle("lost before");
      await this.rest();
    }
    for (const tab of this.tabs) if (tab.isAlive) await tab.die();
    // Whoever comes back later finds all of it, one after the other where two tabs had the same cell.
    const last = await this.open();
    const seen: Written[] = [];
    for (;;) {
      await this.rest();
      seen.push(...this.owed.filter((one) => this.isKept(last, one)));
      const [unsaved] = last.writes.view().unsaved;
      if (unsaved === undefined) break;
      last.writes.drop(unsaved.change);
    }
    return this.owed.filter((one) => {
      const were = this.stored.get(one.cell) ?? [];
      const isStored = were.some((value) =>
        one.isOption ? holds(value, one.what) : sameValue(value, words(one.what)),
      );
      return !isStored && !seen.includes(one);
    });
  }
}

const outcomes = ["ok", "ok", "ok", "refuse", "lost before", "lost after"] as const;

/** What can happen, each as often as it is here. The server answers more often than anything else is done. */
const events: readonly [often: number, happens: (world: World, tab: Tab) => unknown][] = [
  [11, (world, tab) => world.write(tab)],
  [3, (world, tab) => world.paste(tab)],
  [5, (world, tab) => world.type(tab)],
  [5, (world, tab) => world.decide(tab)],
  [3, (world) => world.others()],
  [3, (_, tab) => tab.die()],
  [2, (world) => world.open()],
  [18, (world) => world.answer()],
];
const each = events.flatMap(([often, happens]) => Array.from({ length: often }, () => happens));

async function step(world: World): Promise<void> {
  const alive = world.tabs.filter(({ isAlive }) => isAlive);
  const tab = alive.length === 0 ? await world.open() : world.pick(alive);
  await world.pick(each)(world, tab);
  await world.rest();
}

it.each(Array.from({ length: 150 }, (_, seed) => seed))(
  "nothing that somebody writes vanishes without a word (%i)",
  async (seed) => {
    fakeLocks();
    const world = new World(seed);
    for (let n = 0; n < 60; n += 1) await step(world);
    expect((await world.missing()).map(({ cell, what }) => [cell, what])).toEqual([]);
  },
);
