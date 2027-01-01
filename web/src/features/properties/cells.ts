import type { PropertyValue } from "@/api/types";
import { holdsSeveral, onto, sameValue } from "@/api/values";

import type { CellDrafts } from "./cell-drafts";
import { type CellAt, cellIn, type Change, type WhyNot } from "./change";
import { besideOf, carried, fresh, type Held, whyIn } from "./held";
import { meant } from "./left";

/**
 * What the cells of a screen hold that is not stored. A cell has one value that can be on its way, and beside it whatever was
 * typed over that before it was stored. All of it is written down in this browser with every change.
 */
export class Cells<Group> {
  readonly #all = new Map<string, Held<Group>>();
  readonly #drafts: CellDrafts;
  #isOver = false;

  constructor(drafts: CellDrafts) {
    this.#drafts = drafts;
  }

  /** Nothing more comes in here, and what is written down stays as it is. */
  close(): void {
    this.#isOver = true;
    this.#all.clear();
  }

  get size(): number {
    return this.#all.size;
  }

  get = (key: string): Held<Group> | undefined => this.#all.get(key);
  entries = (): readonly (readonly [key: string, held: Held<Group>])[] => [...this.#all];

  /** Shows a value in its cell, or beside what the cell has. */
  show(held: Held<Group>): void {
    const cell = cellIn(held.change);
    this.put(this.#all.has(cell) ? besideOf(cell) : cell, held);
  }

  /** Somebody is typing in a cell. `null`: the field is closed, and nothing of it is meant any more. */
  typing(at: CellAt, text: string | null): void {
    const cell = cellIn(at);
    const held = this.#all.get(cell);
    if (text === null && held?.standing.is === "typed") {
      this.#all.set(cell, { ...held, typed: null });
      this.free(cell);
    } else if (held !== undefined) this.put(cell, { ...held, typed: text });
    else if (text !== null) {
      const change = { ...at, next: at.base };
      this.put(cell, { ...fresh, change, standing: { is: "typed" }, typed: text });
    }
  }

  /**
   * The field in a cell is gone and nobody has ended it: somebody else has taken its row or its column away, or the person is
   * at another screen. What stood in it is kept and shown from now on, beside a value of the cell that is not stored yet. Gives it.
   */
  leave(at: CellAt): Change | null {
    const cell = cellIn(at);
    const held = this.#all.get(cell);
    if (held === undefined || held.typed === null) return null;
    const left = meant(held, held.typed);
    const isAlone = held.standing.is === "typed";
    if (!isAlone) this.put(cell, { ...held, typed: null });
    if (isAlone && at.row === undefined && sameValue(left.change.next, at.base)) {
      this.#all.set(cell, { ...held, typed: null });
      this.free(cell);
      return null;
    }
    this.put(isAlone ? cell : besideOf(cell), { ...left, group: null });
    return left.change;
  }

  /** Something was typed that is not even sent. It is said, and kept, as what the server refuses. */
  hold(change: Change, why: Extract<WhyNot, { is: "left" | "wrong" }>): void {
    const cell = cellIn(change);
    const held = this.#all.get(cell);
    const isFree =
      held === undefined || held.standing.is === "typed" || held.standing.is === "wrong";
    // A value that waits its turn, or for the person, is not gone because of a text that is none.
    if (!isFree) this.put(cell, { ...held, typed: null });
    this.put(isFree ? cell : besideOf(cell), { ...fresh, change, standing: why });
  }

  /** A value beside its cell goes into it. One that is not stored there and does not go along changes places with it. */
  goBefore(cell: string, key: string, next: Held<Group>): void {
    const main = this.#all.get(cell);
    const typed = main?.typed ?? null;
    const { change } = next;
    // It was not made of what is on its way: it comes to that, or takes its place.
    const isJoined = main?.standing.is === "sending" && holdsSeveral[change.kind];
    const wanted = isJoined ? { ...change, next: onto(main.change.next, change) } : change;
    if (main !== undefined && whyIn(main.standing) !== null && !holdsSeveral[change.kind]) {
      this.put(besideOf(cell), { ...main, typed: null });
      this.#all.delete(cell);
    }
    this.take(wanted, next.group, typed);
    const now = this.#all.get(cell);
    if (now !== undefined) this.put(cell, { ...now, unheard: [...now.unheard, ...next.unheard] });
    this.#remove(key);
  }

  /** A value begins its way. What is not stored yet of this cell goes along, or is what it takes the place of. */
  take(asked: Change, group: Group | null, typed: string | null = null): void {
    const cell = cellIn(asked);
    const held = this.#all.get(cell);
    const isTyped = held?.standing.is === "typed";
    const before = isTyped ? undefined : held;
    // What has landed since the field was opened is what the text in it replaces.
    const now = isTyped && typed === null ? { ...asked, base: held.change.base } : asked;
    // A list can have been opened before the last thing came into the cell: nothing that it does not show is taken away.
    const isJoined = before !== undefined && holdsSeveral[now.kind];
    const change = isJoined ? { ...now, next: onto(before.change.next, now) } : now;
    if (before === undefined && change.row === undefined && sameValue(change.base, change.next)) {
      if (held !== undefined) this.#all.set(cell, { ...held, typed });
      this.free(cell);
      return;
    }
    this.put(cell, {
      change: before === undefined ? change : carried(before, change),
      standing: { is: "sending" },
      typed,
      unheard: before?.unheard ?? [],
      group,
    });
  }

  /** What became of the value in a cell is of use to what was typed over it. */
  tellBeside(cell: string, change: (one: Held<Group>) => Held<Group>): void {
    for (const [key, one] of this.#all)
      if (key !== cell && cellIn(one.change) === cell) this.put(key, change(one));
  }

  /** Nothing of the cell is left to be stored. A field that is open in it goes on, over what is there `now`. */
  free(cell: string, now?: PropertyValue | null): void {
    const held = this.#all.get(cell);
    if (held === undefined) return;
    if (held.typed === null) {
      this.#remove(cell);
      return;
    }
    const { change, standing } = held;
    const shown = standing.is === "taken" ? standing.theirs : change.base;
    const base = now === undefined ? shown : now;
    const typed = { is: "typed" } as const;
    this.put(cell, {
      ...held,
      change: { ...change, base, next: base },
      standing: typed,
      unheard: [],
    });
  }

  #remove(key: string): void {
    this.#all.delete(key);
    if (!this.#isOver) this.#drafts.forget(key);
  }

  put(cell: string, held: Held<Group>): void {
    if (this.#isOver) return;
    this.#all.set(cell, held);
    this.#drafts.keep(cell, held);
  }
}
