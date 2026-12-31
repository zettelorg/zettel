import type { PropertyValue } from "@/api/types";
import { onto, sameValue } from "@/api/values";
import { locks } from "@/lib/page-lock";

import type { CellDrafts } from "./cell-drafts";
import type { CellAt, Change } from "./change";
import { fresh, type Held } from "./held";
import { type DraftOfCell, forget, type Kept, readKept } from "./kept";
import { meant } from "./left";
import { otherTab } from "./tab";

/** The cells that what comes back is shown in. */
interface Cells<Group> {
  look: (at: CellAt) => Promise<PropertyValue | null>;
  isBack: (change: Change) => Promise<void>;
  isWanted: () => boolean;
  /** Shows it in its cell, or beside what the cell has. */
  show: (held: Held<Group>) => void;
}

/** What was written in the cells of a screen and not stored when its tab went. It comes back as soon as that tab is gone. */
export class LeftBehind<Group> {
  readonly #drafts: CellDrafts;
  readonly #cells: Cells<Group>;
  /** Tabs that are waited for. */
  readonly #waited = new Set<string>();

  constructor(drafts: CellDrafts, cells: Cells<Group>) {
    this.#drafts = drafts;
    this.#cells = cells;
  }

  /** Hears of what another tab begins to write, also of one that was opened after this one. Gives how to end that. */
  watch(): () => void {
    // Without locks nobody can tell a tab that is gone from one in which somebody writes: that is asked at the start alone.
    if (locks() === null) return () => undefined;
    const hear = ({ key, newValue }: StorageEvent) => {
      if (newValue !== null && key !== null && this.#drafts.isIn(key)) void this.waitForOthers();
    };
    window.addEventListener("storage", hear);
    return () => window.removeEventListener("storage", hear);
  }

  /** Settles once what the other tabs have that are here now has come back: that is when they are gone. */
  async waitForOthers(): Promise<void> {
    const tabs = [...this.#drafts.ofOthers().keys()].filter((tab) => !this.#waited.has(tab));
    await Promise.all(tabs.map((tab) => this.#takeOver(tab)));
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
    const isStored = await this.#isStored(kept);
    // Nobody is here any more to be shown it: it stays where it is for whoever comes next.
    if (!this.#cells.isWanted()) return;
    if (!isStored) this.#cells.show(heldOf(kept));
    forget(draft);
  }

  /** Whether the server has a value that it was not heard to have taken. */
  async #isStored({ change, typed, wrong }: Kept): Promise<boolean> {
    if (typed !== null || wrong !== null || change.row !== undefined) return false;
    const now = await this.#cells.look(change).catch(() => undefined);
    return now !== undefined && sameValue(onto(now, change), now);
  }
}

function heldOf<Group>({ change, typed, unheard, wrong }: Kept): Held<Group> {
  const is = unheard.length > 0 ? "lost" : "left";
  const held: Held<Group> = { ...fresh, change, unheard, standing: { is } };
  if (typed !== null) return meant(held, typed);
  return wrong === null ? held : { ...held, standing: { is: "wrong", why: wrong } };
}
