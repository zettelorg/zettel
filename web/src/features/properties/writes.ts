import { errorCode, errorMessage } from "@/api/errors";
import { wasRefused } from "@/api/outcome";
import type { PageId, PropertyId, PropertyValue } from "@/api/types";
import { sameValue, type CellChange } from "@/api/values";
import { dropDraft, keepDraft, keptDraft } from "@/lib/drafts";
import { onErase } from "@/lib/erasers";

import { plainText } from "./format";

/** The title of a page stands among its values in a table, and is changed there as they are. */
export const TITLE = "title";
export type ColumnId = PropertyId | typeof TITLE;

/** A change of one cell: which one, what was seen there, and what the person made of it. */
export type Change = Omit<CellChange, "property"> & { page: PageId; column: ColumnId };

/** Why a value is not stored. */
export type WhyNot =
  /** Somebody else has written another value since this one was begun. */
  | { is: "taken"; theirs: PropertyValue | null }
  | { is: "refused"; why: string }
  /** No answer came: it may be stored, or not. */
  | { is: "lost" }
  /** It was typed in a tab that was closed before it was stored. */
  | { is: "left" }
  /** It is no value of this property at all. */
  | { is: "wrong"; why: string };

/** A value that somebody has typed or chosen and the server does not have. */
export interface Unsaved {
  change: Change;
  why: WhyNot;
}

export interface WritesView {
  /** What is shown in the place of what the server has said, by `cellOf`. */
  pending: ReadonlyMap<string, PropertyValue | null>;
  unsaved: readonly Unsaved[];
}

export const cellOf = (page: PageId, column: ColumnId): string => `${page}:${column}`;

/** What the writes need of the screen around them. */
export interface Sending {
  /** Sends one change, `careful` with what may be replaced, or over whatever is there. */
  send: (change: Change, how: "careful" | "anyway") => Promise<void>;
  /** What is in the cell now, as the server has it. */
  look: (page: PageId, column: ColumnId) => Promise<PropertyValue | null>;
}

/** The value that somebody was typing when the page went, by its cell. */
export interface LeftBehind {
  cell: string;
  typed: string;
}

const fromDraft = (kept: unknown): LeftBehind[] =>
  typeof kept === "object" && kept !== null
    ? Object.entries(kept).flatMap(([cell, typed]: [string, unknown]) =>
        typeof typed === "string" ? [{ cell, typed }] : [],
      )
    : [];

/**
 * The values that are on their way to the server, and those that did not get there. **No value that was typed goes
 * without a word**: it is shown from the moment it was written, and stays here until the server has it, or the person has
 * given it up. The changes of one page are sent one after the other. What is typed is kept in this browser meanwhile.
 */
export class ValueWrites {
  readonly #sending: Sending;
  readonly #draft: `form-draft:values:${string}`;
  readonly #listeners = new Set<() => void>();
  readonly #queues = new Map<PageId, Promise<void>>();
  /** What was typed and is not stored, as text: for whoever comes back after the tab was closed. */
  readonly #typed = new Map<string, string>();
  readonly #left: readonly LeftBehind[];
  /** The last change of each cell, so that an earlier answer does not end a later one. */
  readonly #latest = new Map<string, Change>();
  #view: WritesView = { pending: new Map(), unsaved: [] };

  /** `about` names the screen: the page or the database that the cells are of. */
  constructor(about: string, sending: Sending) {
    this.#sending = sending;
    this.#draft = `form-draft:values:${about}`;
    this.#left = fromDraft(keptDraft(this.#draft));
    for (const { cell, typed } of this.#left) this.#typed.set(cell, typed);
    onErase(() => this.#typed.clear());
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  readonly view = (): WritesView => this.#view;

  /** What was typed when this screen was left the last time, and was never stored. */
  leftBehind(): readonly LeftBehind[] {
    return this.#left.filter(({ cell, typed }) => this.#typed.get(cell) === typed);
  }

  /** Somebody is typing in a cell. `null`: they have given it up. */
  typing(cell: string, text: string | null): void {
    if (text === null) this.#typed.delete(cell);
    else this.#typed.set(cell, text);
    if (this.#typed.size === 0) dropDraft(this.#draft);
    else keepDraft(this.#draft, Object.fromEntries(this.#typed));
  }

  /** Shows a value and sends it. Settles when the server has answered, whatever it said. */
  write(change: Change, how: "careful" | "anyway" = "careful"): Promise<void> {
    const cell = cellOf(change.page, change.column);
    if (how === "careful" && sameValue(change.base, change.next)) {
      this.typing(cell, null);
      return Promise.resolve();
    }
    this.#latest.set(cell, change);
    this.typing(cell, plainText(change.next));
    this.#set({
      pending: new Map(this.#view.pending).set(cell, change.next),
      unsaved: this.#without(cell),
    });
    const before = this.#queues.get(change.page) ?? Promise.resolve();
    const sent = before.then(() => this.#send(change, how));
    this.#queues.set(change.page, sent);
    return sent;
  }

  /** The same for many cells that go in one request: all of them are stored, or none. */
  async writeMany(changes: readonly Change[], send: () => Promise<void>): Promise<void> {
    const pending = new Map(this.#view.pending);
    const cells = new Set<string>();
    for (const change of changes) {
      const cell = cellOf(change.page, change.column);
      cells.add(cell);
      this.#latest.set(cell, change);
      pending.set(cell, change.next);
    }
    const unsaved = this.#view.unsaved.filter(
      ({ change }) => !cells.has(cellOf(change.page, change.column)),
    );
    this.#set({ pending, unsaved });
    // After whatever is on its way for any of these pages, and before what follows.
    const before = [...new Set(changes.map(({ page }) => page))].flatMap(
      (page) => this.#queues.get(page) ?? [],
    );
    const sent = Promise.all(before)
      .then(send)
      .then(
        () => this.#over(changes, null),
        (error: unknown) =>
          this.#over(
            changes,
            wasRefused(error) ? { is: "refused", why: errorMessage(error) } : { is: "lost" },
          ),
      );
    for (const { page } of changes) this.#queues.set(page, sent);
    return sent;
  }

  /** Something was typed that is not even sent. It is said, and kept, as what the server refuses. */
  hold(change: Change, why: Extract<WhyNot, { is: "left" | "wrong" }>): void {
    const cell = cellOf(change.page, change.column);
    this.#set({
      ...this.#view,
      unsaved: [...this.#without(cell), { change, why }],
    });
  }

  /** The person lets go of a value that is not stored. */
  drop(change: Change): void {
    const cell = cellOf(change.page, change.column);
    this.typing(cell, null);
    this.#set({ ...this.#view, unsaved: this.#without(cell) });
  }

  #without(cell: string): readonly Unsaved[] {
    return this.#view.unsaved.filter(({ change }) => cellOf(change.page, change.column) !== cell);
  }

  async #send(change: Change, how: "careful" | "anyway"): Promise<void> {
    try {
      await this.#sending.send(change, how);
      this.#over([change], null);
    } catch (error) {
      this.#over([change], await this.#whyNot(change, error));
    }
  }

  async #whyNot({ page, column }: Change, error: unknown): Promise<WhyNot> {
    const code = errorCode(error);
    if (code === "value_changed" || code === "title_changed") {
      const theirs = await this.#sending.look(page, column).catch(() => undefined);
      return theirs === undefined ? { is: "lost" } : { is: "taken", theirs };
    }
    return wasRefused(error) ? { is: "refused", why: errorMessage(error) } : { is: "lost" };
  }

  /** The answer to some changes is there. If a cell was changed again since, this is not the last word on it. */
  #over(changes: readonly Change[], why: WhyNot | null): void {
    const pending = new Map(this.#view.pending);
    const unsaved = new Map(
      this.#view.unsaved.map((one) => [cellOf(one.change.page, one.change.column), one]),
    );
    for (const change of changes) {
      const cell = cellOf(change.page, change.column);
      if (this.#latest.get(cell) !== change) continue;
      this.#latest.delete(cell);
      pending.delete(cell);
      if (why === null) {
        this.typing(cell, null);
        unsaved.delete(cell);
      } else unsaved.set(cell, { change, why });
    }
    this.#set({ pending, unsaved: [...unsaved.values()] });
  }

  #set(view: WritesView): void {
    this.#view = view;
    for (const listener of [...this.#listeners]) listener();
  }
}
