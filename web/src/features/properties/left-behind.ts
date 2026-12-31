import type { PropertyValue } from "@/api/types";
import { onto, sameValue } from "@/api/values";
import { locks } from "@/lib/page-lock";

import type { CellDrafts } from "./cell-drafts";
import { type CellAt, cellIn, type Change } from "./change";
import { fresh, type Held } from "./held";
import { type DraftOfCell, forget, type Kept, readKept } from "./kept";
import { reread } from "./left";
import { otherTab } from "./tab";

/** The cells that what comes back is shown in. */
interface Cells<Group> {
  look: (at: CellAt) => Promise<PropertyValue | null>;
  isBack: (change: Change) => Promise<void>;
  isWanted: () => boolean;
  holds: (cell: string) => boolean;
  show: (cell: string, held: Held<Group>) => void;
}

/**
 * What was written in the cells of a screen and not stored when its field, its screen or its tab went. It comes back as
 * soon as nobody else has it any more. Of several for one cell each is shown when the one before it is decided.
 */
export class LeftBehind<Group> {
  readonly #drafts: CellDrafts;
  readonly #cells: Cells<Group>;
  /** What waits for its cell, which has something newer. */
  readonly #later = new Map<string, readonly DraftOfCell[]>();
  /** Tabs that are waited for. */
  readonly #waited = new Set<string>();

  constructor(drafts: CellDrafts, cells: Cells<Group>) {
    this.#drafts = drafts;
    this.#cells = cells;
  }

  /** `here`: what this tab has itself. The fields that were open in it are gone with the screen before. */
  async restore(here: readonly (readonly [string, Held<Group>])[]): Promise<void> {
    for (const [cell, held] of here) if (held.typed !== null) this.#close(cell, held, held.typed);
    await this.#waitForOthers();
  }

  /** Hears of what another tab begins to write, also of one that was opened after this one. Gives how to end that. */
  watch(): () => void {
    // Without locks nobody can tell a tab that is gone from one in which somebody writes: that is asked at the start alone.
    if (locks() === null) return () => undefined;
    const hear = ({ key, newValue }: StorageEvent) => {
      if (newValue !== null && key !== null && this.#drafts.isIn(key)) void this.#waitForOthers();
    };
    window.addEventListener("storage", hear);
    return () => window.removeEventListener("storage", hear);
  }

  async #waitForOthers(): Promise<void> {
    const tabs = [...this.#drafts.ofOthers().keys()].filter((tab) => !this.#waited.has(tab));
    await Promise.all(tabs.map((tab) => this.#takeOver(tab)));
  }

  /** The cell is free for what else there is of it. */
  bringNext(cell: string): void {
    const [next, ...later] = this.#later.get(cell) ?? [];
    this.#later.set(cell, later);
    if (next !== undefined) void this.#bringBack(next);
  }

  #wait(cell: string, draft: DraftOfCell): void {
    this.#later.set(cell, [...(this.#later.get(cell) ?? []), draft]);
  }

  #close(cell: string, held: Held<Group>, typed: string): void {
    if (held.standing.is === "typed") {
      this.#cells.show(cell, meant(held, typed));
      return;
    }
    // It comes after the value that is not stored yet.
    this.#wait(cell, this.#drafts.keepLeft(held.change, typed));
    this.#cells.show(cell, { ...held, typed: null });
  }

  async #takeOver(tab: string): Promise<void> {
    this.#waited.add(tab);
    const gone = await otherTab(tab);
    try {
      if (!this.#cells.isWanted()) return;
      // What it had last, and not what it had when the waiting began.
      const drafts = this.#drafts.ofOthers().get(tab) ?? [];
      await Promise.all(drafts.map((draft) => this.#bringBack(draft)));
    } finally {
      this.#waited.delete(tab);
      gone.release();
    }
  }

  async #bringBack(draft: DraftOfCell): Promise<void> {
    const kept = readKept(draft);
    if (kept === null) return;
    await this.#cells.isBack(kept.change);
    const cell = cellIn(kept.change);
    const isStored = !this.#cells.holds(cell) && (await this.#isStored(kept));
    // What this tab has of the cell is newer, also if it was written while the server was asked.
    if (this.#cells.holds(cell)) {
      this.#wait(cell, draft);
      return;
    }
    if (!this.#cells.isWanted()) return;
    if (!isStored) this.#cells.show(cell, heldOf(kept));
    forget(draft);
    if (isStored) this.bringNext(cell);
  }

  /** Whether the server has a value that it was not heard to have taken. */
  async #isStored({ change, typed, wrong }: Kept): Promise<boolean> {
    if (typed !== null || wrong !== null || change.row !== undefined) return false;
    const now = await this.#cells.look(change).catch(() => undefined);
    return now !== undefined && sameValue(onto(now, change), now);
  }
}

/** What stood in a field as the value that it means. */
function meant<Group>(held: Held<Group>, typed: string): Held<Group> {
  const [change, standing] = reread(held.change, typed);
  return { ...held, change, standing, typed: null };
}

function heldOf<Group>({ change, typed, unheard, wrong }: Kept): Held<Group> {
  const is = unheard.length > 0 ? "lost" : "left";
  const held: Held<Group> = { ...fresh, change, unheard, standing: { is } };
  if (typed !== null) return meant(held, typed);
  return wrong === null ? held : { ...held, standing: { is: "wrong", why: wrong } };
}
