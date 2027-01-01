import { vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { PageId, PropertyId, PropertyValue } from "@/api/types";
import { onto, sameValue, thingsIn } from "@/api/values";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { random } from "@/test/random";

import type { Change } from "../change";
import type { editingOf } from "../use-cell-editing";
import type { ValueWrites } from "../writes";

const outcomes = ["ok", "ok", "ok", "refuse", "lost before", "lost after"] as const;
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
export interface Written {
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

/** A field that is open in a cell. */
interface Field {
  heard: ReturnType<typeof editingOf>;
  text: string;
}

export interface Tab {
  writes: ValueWrites<object>;
  /** The fields that are open, by their cells. */
  fields: Map<string, Field>;
  /** Somebody looks at the screen again, or goes to another one, which takes every field of it away. */
  come: () => void;
  leave: () => Promise<void>;
  isHere: boolean;
  hearOf: typeof editingOf;
  /** The tab is gone, however it went: nothing of it runs any more. */
  die: () => Promise<void>;
  isAlive: boolean;
}

/** A server, a network that loses answers, and tabs in which one person writes while others do as well. */
export class World {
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
    const { ValueWrites: Writes } = await import("../writes");
    const { editingOf: hearOf } = await import("../use-cell-editing");
    const { runErasers } = await import("@/lib/erasers");
    const make = () =>
      new Writes<object>("rows.1", testId("PageId", 9), {
        send: (changes) => this.#send(changes),
        look: ({ page, column }) => Promise.resolve(this.server.get(nameOf(page, column)) ?? null),
      });
    let stop: () => void = () => undefined;
    const tab: Tab = {
      writes: make(),
      fields: new Map(),
      isAlive: true,
      isHere: false,
      hearOf,
      come: () => {
        // As `Living` does: what holds nothing any more is made anew.
        if (tab.writes.isIdle()) {
          tab.writes.close();
          tab.writes = make();
        }
        tab.isHere = true;
        stop = tab.writes.subscribe(() => undefined);
        // It goes on for as long as another tab is there that may leave something.
        void tab.writes.restore();
      },
      leave: async () => {
        tab.isHere = false;
        stop();
        for (const field of tab.fields.values()) field.heard.onGone();
        tab.fields.clear();
        await this.rest();
      },
      die: async () => {
        tab.isAlive = false;
        tab.fields.clear();
        await runErasers();
      },
    };
    this.tabs.push(tab);
    tab.come();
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

  /** Whether a tab shows a value somewhere that is not stored: in the cell, in its field, or among those that wait for the person. */
  isKept({ writes, fields }: Tab, { cell, what, isOption }: Written): boolean {
    const { pending, unsaved } = writes.view();
    const here = [
      pending.get(cell) ?? null,
      ...unsaved.flatMap(({ change }) =>
        nameOf(change.page, change.column) === cell ? [change.next] : [],
      ),
    ];
    if (!isOption && fields.get(cell)?.text === what) return true;
    return here.some((value) => (isOption ? holds(value, what) : sameValue(value, words(what))));
  }

  #lets(cell: string, isMeant: (one: Written) => boolean): void {
    this.owed = this.owed.filter((one) => one.cell !== cell || !isMeant(one));
  }

  /** What the cell itself has goes when somebody writes over it: they have seen it. What stands beside it stays. */
  #writesOver({ writes }: Tab, cell: string): void {
    const { pending, unsaved } = writes.view();
    const main = pending.get(cell) ?? unsaved.find(({ key }) => key === cell)?.change.next ?? null;
    this.#lets(cell, ({ what }) => main !== null && sameValue(main, words(what)));
  }

  /** The person has made something of a cell. */
  #owe(tab: Tab, { page, column, base, next }: Change): void {
    const cell = nameOf(page, column);
    if (next?.kind === "text") {
      this.#writesOver(tab, cell);
      this.owed.push({ tab, cell, what: next.text, isOption: false });
      return;
    }
    for (const { id } of options) {
      if (holds(base, id) && !holds(next, id)) this.#lets(cell, ({ what }) => what === id);
      if (!holds(base, id) && holds(next, id))
        this.owed.push({ tab, cell, what: id, isOption: true });
    }
  }

  press(tab: Tab): void {
    const change = this.#press(tab, this.pick(pages));
    this.#owe(tab, change);
    void tab.writes.write(change);
  }

  paste(tab: Tab): void {
    // The rows that somebody is writing in are none of a paste.
    const changes = pages.flatMap((page) =>
      tab.fields.has(nameOf(page, note)) ? [] : [this.#text(tab, page), this.#press(tab, page)],
    );
    for (const change of changes) this.#owe(tab, change);
    void tab.writes.writeMany(changes, {});
  }

  /** Types in a cell. The field stays open. */
  type(tab: Tab): void {
    const page = this.pick(pages);
    const cell = nameOf(page, note);
    const { next, ...at } = this.#text(tab, page);
    if (next?.kind !== "text") return;
    const field = tab.fields.get(cell) ?? { heard: tab.hearOf(tab.writes, at), text: "" };
    this.#lets(cell, ({ what }) => what === field.text);
    const text = this.next() < 0.3 ? `${next.text} ${"long ".repeat(500)}`.trim() : next.text;
    tab.fields.set(cell, { ...field, text });
    field.heard.onTyped(text);
    this.owed.push({ tab, cell, what: text, isOption: false });
  }

  /** Ends a field: with Enter, with Escape, with a text that is no value, or because its row or its column is gone. */
  end(
    tab: Tab,
    how = this.pick(["save", "save", "save", "escape", "wrong", "gone", "gone"]),
  ): void {
    if (tab.fields.size === 0) return;
    const [cell, { heard, text }] = this.pick([...tab.fields]);
    if (how === "save") {
      this.#writesOver(tab, cell);
      heard.onSave(words(text));
    } else if (how === "wrong") {
      const { unsaved } = tab.writes.view();
      if (unsaved.some(({ key, why }) => key === cell && why.is === "wrong"))
        this.#writesOver(tab, cell);
      heard.onWrong(text, "no");
    } else if (how === "gone") heard.onGone();
    else {
      this.#lets(cell, ({ what }) => what === text);
      heard.onTyped(null);
    }
    tab.fields.delete(cell);
  }

  /** Opens a cell, looks at it, and goes on. */
  look(tab: Tab): void {
    const { next: _, ...at } = this.#text(tab, this.pick(pages));
    if (!tab.fields.has(nameOf(at.page, note))) tab.hearOf(tab.writes, at).onGone();
  }

  decide(tab: Tab): void {
    const { unsaved } = tab.writes.view();
    if (unsaved.length === 0) return;
    const { change, key } = this.pick(unsaved);
    const cell = nameOf(change.page, change.column);
    if (this.next() < 0.6) {
      // It goes in the place of one that only waits its turn.
      if (tab.writes.view().pending.has(cell)) this.#writesOver(tab, cell);
      void tab.writes.again(change, key);
    } else {
      this.#lets(cell, ({ what, isOption }) =>
        isOption ? holds(change.next, what) : sameValue(change.next, words(what)),
      );
      tab.writes.drop(change, key);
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

  #isStored({ cell, what, isOption }: Written): boolean {
    const were = this.stored.get(cell) ?? [];
    return were.some((value) => (isOption ? holds(value, what) : sameValue(value, words(what))));
  }

  /** What somebody has written in a tab that is there, and does not see in it now. */
  hidden(): Written[] {
    return this.owed.filter(
      (one) =>
        one.tab.isAlive && one.tab.isHere && !this.isKept(one.tab, one) && !this.#isStored(one),
    );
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
      last.writes.drop(unsaved.change, unsaved.key);
    }
    return this.owed.filter((one) => !this.#isStored(one) && !seen.includes(one));
  }
}
