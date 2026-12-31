import { behaviourOf, errorCode, errorMessage } from "@/api/errors";
import { wasRefused } from "@/api/outcome";
import type { PageId, PropertyValue } from "@/api/types";
import { sameValue } from "@/api/values";
import { holdWork } from "@/editor";
import { onErase } from "@/lib/erasers";
import { showToast } from "@/ui";

import { type CellAt, cellIn, type Change, type Unsaved, type WhyNot } from "./change";
import { plainText } from "./format";
import { LeftBehind } from "./left-behind";
import { CellDrafts } from "./cell-drafts";
import { carried, fresh, type Held, lookedAt, partsOf, turnsOf, whyIn } from "./held";
import { Turns } from "./turns";

export interface WritesView {
  /** What is shown in the place of what the server has said, by `cellOf`. */
  pending: ReadonlyMap<string, PropertyValue | null>;
  unsaved: readonly Unsaved[];
}

/** What the writes need of the screen around them. `Group` is what several changes are undone by as one. */
export interface Sending<Group = never> {
  /** Sends changes as one request, each with what it may replace: all of them are stored, or none. */
  send: (changes: readonly Change[], group: Group | null) => Promise<void>;
  /** What is in the cell now, as the server has it. */
  look: (at: CellAt) => Promise<PropertyValue | null>;
  /** The page of a cell, for the draft: a row that is just being made is called something else on the screen. */
  pageOf?: (page: PageId) => PageId;
  /** Something was kept when the screen was left. It is shown once this has settled. */
  isBack?: (change: Change) => Promise<void>;
}

/** The screen is gone that would show it. */
const sayAway = ({ next }: Change) =>
  showToast({
    title: "A value was not saved",
    description: `“${plainText(next)}” is kept in this browser, and is there again when you open its page.`,
    tone: "danger",
    timeout: 0,
  });

/** Whether the server was asked and said no to these changes, so that each can be tried by itself. */
const isAboutThem = (error: unknown): boolean =>
  wasRefused(error) && behaviourOf(error) !== "sign_in" && errorCode(error) !== "rate_limited";

/**
 * The one owner of what somebody writes into cells. **Each value is stored on the server, or on its way, or kept and shown to
 * its person**, and here is where that is decided. The changes of one page go out one after the other. A change that failed while
 * a later one of the same cell was waiting is carried on in that one. All of it is written down in this browser as well,
 * from the first letter on.
 */
export class ValueWrites<Group = never> {
  /** What the tab calls the words that would be lost with it. */
  readonly #work: string;
  readonly #about: PageId;
  readonly #sending: Sending<Group>;
  readonly #listeners = new Set<() => void>();
  readonly #turns = new Turns();
  readonly #cells = new Map<string, Held<Group>>();
  readonly #drafts: CellDrafts;
  readonly #left: LeftBehind<Group>;
  readonly #forgotten: () => void;
  readonly #unwatch: () => void;
  #isOver = false;
  #view: WritesView = { pending: new Map(), unsaved: [] };

  /** `scope` names the screen: two kinds of screen of one page never have the same one. */
  constructor(scope: string, about: PageId, sending: Sending<Group>) {
    this.#work = `values:${scope}`;
    this.#about = about;
    this.#sending = sending;
    this.#drafts = new CellDrafts(scope, (page) => sending.pageOf?.(page) ?? page);
    this.#left = new LeftBehind(this.#drafts, {
      look: sending.look,
      isBack: async (change) => sending.isBack?.(change),
      // Without anybody to be shown it, it stays where it is for whoever comes next.
      isWanted: () => !this.#isOver && this.#listeners.size > 0,
      holds: (cell) => this.#cells.has(cell),
      show: (cell, held) => {
        this.#put(cell, held);
        this.#say();
      },
    });
    this.#unwatch = this.#left.watch();
    this.#forgotten = onErase(() => this.#end());
  }

  /** Nothing of it is meant any more: somebody else is at this browser, or nobody needs it. */
  #end(): void {
    if (!this.#isOver) holdWork(this.#work, null);
    this.#isOver = true;
    this.#cells.clear();
    this.#unwatch();
  }

  close(): void {
    this.#forgotten();
    this.#end();
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  readonly view = (): WritesView => this.#view;

  /** Whether it holds nothing and nobody looks at it. */
  isIdle(): boolean {
    return this.#isOver || (this.#cells.size === 0 && this.#listeners.size === 0);
  }

  /** Settles once nothing is on its way. */
  settled(): Promise<void> {
    return this.#turns.settled();
  }

  /** Somebody is typing in a cell. `null`: the field is closed, and nothing of it is meant any more. */
  typing(at: CellAt, text: string | null): void {
    const cell = cellIn(at);
    const held = this.#cells.get(cell);
    if (text === null && held?.standing.is === "typed") {
      this.#cells.set(cell, { ...held, typed: null });
      this.#stored(cell);
    } else if (held !== undefined) this.#put(cell, { ...held, typed: text });
    else if (text !== null) {
      const change = { ...at, next: at.base };
      this.#put(cell, { ...fresh, change, standing: { is: "typed" }, typed: text });
    }
    this.#say();
  }

  /** Shows a value and sends it. Settles when the server has answered, whatever it said. */
  write(change: Change, group: Group | null = null): Promise<void> {
    this.#take(change, group);
    this.#say();
    return this.#turns.take(turnsOf(change), () => this.#go(cellIn(change)));
  }

  /** The same for many cells, which go in one request. If that is refused, each row goes by itself: only what is refused stays. */
  writeMany(changes: readonly Change[], group: Group | null): Promise<void> {
    for (const change of changes) this.#take(change, group);
    this.#say();
    const pages = [...new Set(changes.map(({ page }) => page))];
    return this.#turns.take(pages, () => this.#goTogether(changes.map(cellIn)));
  }

  /** Something was typed that is not even sent. It is said, and kept, as what the server refuses. */
  hold(change: Change, why: Extract<WhyNot, { is: "left" | "wrong" }>): void {
    const cell = cellIn(change);
    this.#put(cell, { ...(this.#cells.get(cell) ?? fresh), change, standing: why, typed: null });
    this.#say();
  }

  /**
   * The person wants a value stored that is not. Over what somebody else has written it goes only if they were shown that,
   * and over that alone.
   */
  again(change: Change): Promise<void> {
    const cell = cellIn(change);
    const held = this.#cells.get(cell);
    if (held === undefined || whyIn(held.standing) === null) return Promise.resolve();
    const { standing } = held;
    const base = standing.is === "taken" ? standing.theirs : held.change.base;
    this.#put(cell, { ...held, change: { ...held.change, base }, standing: { is: "sending" } });
    this.#say();
    return this.#turns.take(turnsOf(held.change), () => this.#go(cell));
  }

  /** The person lets go of a value that is not stored. */
  drop(change: Change): void {
    this.#stored(cellIn(change));
    this.#say();
  }

  /**
   * What was typed on this screen before it was left, and never stored: by this tab, or by one that is gone. It is shown
   * again, and stays where it is written down until the person has decided.
   */
  restore(): Promise<void> {
    return this.#left.restore([...this.#cells]);
  }

  /** A value begins its way. What is not stored yet of this cell goes along, or is what it takes the place of. */
  #take(change: Change, group: Group | null): void {
    const cell = cellIn(change);
    const held = this.#cells.get(cell);
    const before = held === undefined || held.standing.is === "typed" ? null : held;
    if (before === null && change.row === undefined && sameValue(change.base, change.next)) {
      this.#stored(cell);
      return;
    }
    this.#put(cell, {
      change: before === null ? change : carried(before, change),
      standing: { is: "sending" },
      typed: null,
      unheard: before?.unheard ?? [],
      group,
    });
  }

  /** Those of the cells that still wait to be sent. */
  #waiting(cells: readonly string[]): Held<Group>[] {
    return cells.flatMap((cell) => {
      const held = this.#cells.get(cell);
      return held?.standing.is === "sending" ? [held] : [];
    });
  }

  async #go(cell: string): Promise<void> {
    let [held] = this.#waiting([cell]);
    if (held === undefined) return;
    if (held.unheard.length > 0 && held.change.row === undefined) {
      if (!(await this.#lookFirst(cell))) return;
      [held] = this.#waiting([cell]);
      if (held === undefined) return;
    }
    const sent = held.change;
    try {
      await this.#sending.send([sent], held.group);
      this.#landed(sent);
    } catch (error) {
      this.#failed(sent, await this.#whyNot(sent, error));
    }
    this.#say();
  }

  async #goTogether(cells: readonly string[]): Promise<void> {
    const waiting = this.#waiting(cells);
    const alone = waiting.filter(({ unheard }) => unheard.length > 0);
    const together = waiting.filter((one) => !alone.includes(one)).map(({ change }) => change);
    for (const { change } of alone) await this.#go(cellIn(change));
    const [first, second] = together;
    if (first !== undefined && second === undefined) await this.#go(cellIn(first));
    if (second === undefined) return;
    try {
      await this.#sending.send(together, waiting[0]?.group ?? null);
      for (const change of together) this.#landed(change);
    } catch (error) {
      if (isAboutThem(error)) {
        for (const part of partsOf(together)) await this.#goTogether(part.map(cellIn));
        return;
      }
      const why = await this.#whyNot(null, error);
      for (const change of together) this.#failed(change, why);
    }
    this.#say();
  }

  /**
   * Nobody knows what became of an earlier try. What is there now tells: the value itself, what was there before, or what
   * somebody else has written. `false`: there is nothing to send any more.
   */
  async #lookFirst(cell: string): Promise<boolean> {
    const at = this.#cells.get(cell)?.change;
    if (at === undefined) return false;
    const now = await this.#sending.look(at).catch(() => undefined);
    const held = this.#cells.get(cell);
    if (held === undefined) return false;
    if (now === undefined) {
      this.#put(cell, { ...held, standing: { is: "lost" } });
      this.#say();
      return false;
    }
    const looked = lookedAt(held, now);
    if (looked === null) this.#stored(cell);
    else this.#put(cell, looked);
    this.#say();
    return true;
  }

  async #whyNot(change: Change | null, error: unknown): Promise<WhyNot> {
    const code = errorCode(error);
    if (change !== null && (code === "value_changed" || code === "title_changed")) {
      const theirs = await this.#sending.look(change).catch(() => undefined);
      return theirs === undefined
        ? { is: "refused", why: "Somebody else has changed it." }
        : { is: "taken", theirs };
    }
    return wasRefused(error) ? { is: "refused", why: errorMessage(error) } : { is: "lost" };
  }

  /** The server has it. If the cell was changed again since, that change stands on this one. */
  #landed(sent: Change): void {
    const cell = cellIn(sent);
    const held = this.#cells.get(cell);
    if (held === undefined) return;
    const { row: _, ...at } = held.change;
    if (held.change === sent || sameValue(held.change.next, sent.next)) this.#stored(cell);
    else this.#put(cell, { ...held, change: { ...at, base: sent.next }, unheard: [] });
    // The row has a page now, by which its other cells are found after a reload.
    if (sent.row === undefined) return;
    for (const [other, one] of this.#cells)
      if (one.change.page === sent.page) this.#put(other, one);
  }

  /** It is not stored. If a later change of the cell waits already, that one still says what it replaces, and goes next. */
  #failed(sent: Change, why: WhyNot): void {
    const cell = cellIn(sent);
    const held = this.#cells.get(cell);
    if (held === undefined) return;
    if (why.is === "taken" && sameValue(why.theirs, sent.next)) {
      this.#landed(sent);
      return;
    }
    const unheard = why.is === "lost" ? [...held.unheard, sent.next] : held.unheard;
    const isLast = held.change === sent;
    this.#put(cell, { ...held, unheard, ...(isLast && { standing: why, group: null }) });
    if (isLast && this.#listeners.size === 0 && !this.#isOver) sayAway(sent);
  }

  /** Nothing of the cell is left to be stored. A field that is open in it goes on. */
  #stored(cell: string): void {
    const held = this.#cells.get(cell);
    if (held === undefined) return;
    if (held.typed !== null) {
      const { base } = held.change;
      this.#put(cell, {
        ...held,
        change: { ...held.change, next: base },
        standing: { is: "typed" },
        unheard: [],
      });
      return;
    }
    this.#cells.delete(cell);
    if (!this.#isOver) this.#drafts.forget(held.change);
    this.#left.bringNext(cell);
  }

  #put(cell: string, held: Held<Group>): void {
    if (this.#isOver) return;
    this.#cells.set(cell, held);
    this.#drafts.keep(held);
  }

  #say(): void {
    const all = [...this.#cells];
    this.#view = {
      pending: new Map(
        all.flatMap(([cell, { standing, change }]) =>
          standing.is === "sending" ? [[cell, change.next] as const] : [],
        ),
      ),
      unsaved: all.flatMap(([, { standing, change }]) => {
        const why = whyIn(standing);
        return why === null ? [] : [{ change, why }];
      }),
    };
    if (!this.#isOver) {
      const text = all.map(([, { typed, change }]) => typed ?? plainText(change.next)).join("\n");
      holdWork(this.#work, all.length === 0 ? null : { page: this.#about, text });
    }
    for (const listener of [...this.#listeners]) listener();
  }
}
