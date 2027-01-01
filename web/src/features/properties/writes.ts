import type { PageId, PropertyValue } from "@/api/types";
import { sameValue } from "@/api/values";
import { holdWork } from "@/editor";
import { onErase } from "@/lib/erasers";

import { type CellAt, cellIn, type Change, type Unsaved, type WhyNot } from "./change";
import { isAboutThem, sayAway, whyNot } from "./failed";
import { plainText } from "./format";
import { LeftBehind } from "./left-behind";
import { CellDrafts } from "./cell-drafts";
import { Cells } from "./cells";
import { type Held, lookedAt, partsOf, turnsOf, whyIn } from "./held";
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
  /** What a change is undone by that is made now and by itself. */
  group?: () => Group;
  /** Something was kept when the screen was left. It is shown once this has settled. */
  isBack?: (change: Change) => Promise<void>;
}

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
  readonly #cells: Cells<Group>;
  readonly #left: LeftBehind<Group>;
  readonly #forgotten: () => void;
  readonly #unwatch: () => void;
  /** What was asked for last in a cell and is not there yet, such as an option that has to be made first. */
  readonly #wishes = new Map<string, object>();
  #isOver = false;
  #view: WritesView = { pending: new Map(), unsaved: [] };

  /** `scope` names the screen: two kinds of screen of one page never have the same one. */
  constructor(scope: string, about: PageId, sending: Sending<Group>) {
    this.#work = `values:${scope}`;
    this.#about = about;
    this.#sending = sending;
    const drafts = new CellDrafts(scope, (page) => sending.pageOf?.(page) ?? page);
    this.#cells = new Cells(drafts);
    this.#left = new LeftBehind(drafts, {
      look: sending.look,
      isBack: async (change) => sending.isBack?.(change),
      // Without anybody to be shown it, it stays where it is for whoever comes next.
      isWanted: () => !this.#isOver && this.#listeners.size > 0,
      show: (held) => {
        this.#cells.show(held);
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
    this.#cells.close();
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
    this.#cells.typing(at, text);
    this.#say();
  }

  /** The field in a cell is gone and nobody has ended it. What stood in it is kept and shown from now on. */
  leave(at: CellAt): void {
    const left = this.#cells.leave(at);
    if (left !== null && this.#listeners.size === 0) sayAway(left);
    this.#say();
  }

  /** Something was typed that is not even sent. It is said, and kept, as what the server refuses. */
  hold(change: Change, why: Extract<WhyNot, { is: "left" | "wrong" }>): void {
    this.#cells.hold(change, why);
    this.#say();
  }

  /** Something is to come into a cell. Tells later on whether the person has put nothing else there since. */
  wish(at: CellAt): () => boolean {
    const mine = {};
    this.#wishes.set(cellIn(at), mine);
    return () => this.#wishes.get(cellIn(at)) === mine;
  }

  /** Shows a value and sends it. Settles when the server has answered, whatever it said. */
  write(change: Change, group: Group | null = this.#sending.group?.() ?? null): Promise<void> {
    this.#wishes.delete(cellIn(change));
    this.#cells.take(change, group);
    this.#say();
    return this.#turns.take(turnsOf(change), () => this.#go(cellIn(change)));
  }

  /** The same for many cells, which go in one request. If that is refused, each row goes by itself: only what is refused stays. */
  writeMany(changes: readonly Change[], group: Group | null): Promise<void> {
    for (const change of changes) {
      this.#wishes.delete(cellIn(change));
      this.#cells.take(change, group);
    }
    this.#say();
    const pages = [...new Set(changes.map(({ page }) => page))];
    return this.#turns.take(pages, () => this.#goTogether(changes.map(cellIn)));
  }

  /**
   * The person wants a value stored that is not. Over what somebody else has written it goes only if they were shown that,
   * and over that alone. `key` says which one, where a cell has several.
   */
  again(change: Change, key = cellIn(change)): Promise<void> {
    const held = this.#cells.get(key);
    if (held === undefined || whyIn(held.standing) === null) return Promise.resolve();
    const { standing } = held;
    const base = standing.is === "taken" ? standing.theirs : held.change.base;
    const cell = cellIn(change);
    const next = {
      ...held,
      change: { ...held.change, base },
      standing: { is: "sending" },
      group: this.#sending.group?.() ?? null,
    } as const;
    if (key === cell) this.#cells.put(cell, next);
    else this.#cells.goBefore(cell, key, next);
    this.#say();
    return this.#turns.take(turnsOf(held.change), () => this.#go(cell));
  }

  /** The person lets go of a value that is not stored. */
  drop(change: Change, key = cellIn(change)): void {
    this.#cells.free(key);
    this.#say();
  }

  /** Shows what another tab has left, now or once it is gone. */
  restore(): Promise<void> {
    return this.#left.waitForOthers();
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
      this.#failed(sent, await whyNot(error, () => this.#sending.look(sent)));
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
      const why = await whyNot(error);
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
      this.#cells.put(cell, { ...held, standing: { is: "lost" } });
      this.#say();
      return false;
    }
    const looked = lookedAt(held, now);
    if (looked === null) this.#cells.free(cell, now);
    else this.#cells.put(cell, looked);
    this.#say();
    return true;
  }

  /** The server has it. If the cell was changed again since, that change stands on this one. */
  #landed(sent: Change): void {
    const cell = cellIn(sent);
    const held = this.#cells.get(cell);
    if (held === undefined) return;
    const { row: _, ...at } = held.change;
    if (held.change === sent || sameValue(held.change.next, sent.next))
      this.#cells.free(cell, sent.next);
    else this.#cells.put(cell, { ...held, change: { ...at, base: sent.next }, unheard: [] });
    this.#cells.tellBeside(cell, (one) =>
      sameValue(one.change.base, sent.base)
        ? { ...one, change: { ...one.change, base: sent.next } }
        : one,
    );
    // The row has a page now, by which its other cells are found after a reload.
    if (sent.row === undefined) return;
    for (const [other, one] of this.#cells.entries())
      if (one.change.page === sent.page) this.#cells.put(other, one);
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
    if (why.is === "lost")
      this.#cells.tellBeside(cell, (one) => ({ ...one, unheard: [...one.unheard, sent.next] }));
    this.#cells.put(cell, { ...held, unheard, ...(isLast && { standing: why, group: null }) });
    if (isLast && this.#listeners.size === 0 && !this.#isOver) sayAway(sent);
  }

  #say(): void {
    const all = this.#cells.entries();
    this.#view = {
      pending: new Map(
        all.flatMap(([cell, { standing, change }]) =>
          standing.is === "sending" ? [[cell, change.next] as const] : [],
        ),
      ),
      unsaved: all.flatMap(([key, { standing, change }]) => {
        const why = whyIn(standing);
        return why === null ? [] : [{ key, change, why }];
      }),
    };
    if (!this.#isOver) {
      const text = all.map(([, { typed, change }]) => typed ?? plainText(change.next)).join("\n");
      holdWork(this.#work, all.length === 0 ? null : { page: this.#about, text });
    }
    for (const listener of [...this.#listeners]) listener();
  }
}
