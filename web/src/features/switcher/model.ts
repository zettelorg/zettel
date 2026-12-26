import type { Favorite, PageId, RecentPage } from "@/api/types";
import type { Sources } from "@/features/home";
import type { IndexState } from "@/lib/title-index";

import {
  matchingActions,
  newNamed,
  readText,
  type Action,
  type Offer,
  type Typed,
} from "./actions";
import { foundByTitle, resting } from "./found";
import { initialRows, lastRows, type LastRows, type RowsEvent } from "./last-rows";
import { described, switcherRows, withoutGone, type Groups, type Row } from "./rows";

/** Where a chosen row is to open: in place of this screen, or in a tab of its own. */
export type Target = "here" | "new_tab";

/** How long after the last key a screen reader is told what the list holds. */
export const ANNOUNCE_MS = 500;

/** The time, and a way to be called later. A test brings its own. */
export interface Clock {
  now: () => number;
  /** Calls `run` in `ms` milliseconds, unless the result is called first. */
  after: (ms: number, run: () => void) => () => void;
}

const wallClock: Clock = {
  now: () => performance.now(),
  after: (ms, run) => {
    const timer = setTimeout(run, ms);
    return () => {
      clearTimeout(timer);
    };
  },
};

/** Everything the list is made of that is not typed. */
export interface Lists {
  /** The pages the reader can open, or `null` until they are known. */
  sources: Sources | null;
  recent: readonly RecentPage[];
  favourites: readonly Favorite[];
  actions: readonly Action[];
  /** Where a page called what was typed can be made. None for a reader who may write nowhere. */
  offers: readonly Offer[];
  /** The page that is open behind the switcher. */
  onScreen: PageId | null;
  /** False when the workspace has more pages than the browser holds. */
  complete: boolean;
}

/**
 * A line under the list:
 * - `nothing`: the typing has rested on a text that finds nothing;
 * - `reading`: the titles are not all there yet;
 * - `unavailable`: this browser cannot search titles;
 * - `incomplete`: the workspace has more pages than are searched;
 * - `empty`: nothing was typed, and there is nothing to offer yet.
 */
export type Note = "nothing" | "reading" | "unavailable" | "incomplete" | "empty";

export interface SwitcherView {
  text: string;
  rows: readonly Row[];
  /** The rows are those of an earlier text, and cannot be chosen. */
  dimmed: boolean;
  /**
   * The row that Enter opens, by its key, or `null` when no row can be chosen: while the rows are
   * dimmed, and for the moment in which they are not yet the answer to what is typed.
   */
  selected: Row["key"] | null;
  /** What is typed has no answer yet: the rows are those of the text before. */
  pending: boolean;
  note: Note | null;
  /** For a screen reader, once the typing has rested. */
  announcement: string;
}

/** The index of titles as the switcher uses it. */
export interface TitleSource {
  ask: (text: string) => void;
  state: () => IndexState<PageId>;
  subscribe: (listener: () => void) => () => void;
}

const noLists: Lists = {
  sources: null,
  recent: [],
  favourites: [],
  actions: [],
  offers: [],
  onScreen: null,
  complete: true,
};
const noGroups: Groups = { recent: [], favourites: [], pages: [], actions: [] };

/**
 * Whether a row may be selected without a key or the pointer, so that Enter alone runs it.
 *
 * A page may: opening one changes nothing. An action may only after a `>`, which asks for
 * actions; among titles, the words were meant for a page, and Enter must not run what happens
 * to share a word with one. And what creates or changes something, as a new page does, only
 * when words after the `>` have named it: never by being first in a list. Every action says
 * which of the two it is (`Action.effect`), so no new one comes past this.
 */
export function selectedByItself(row: Row, typed: Typed): boolean {
  if (row.kind === "page") return true;
  if (typed.only !== "actions") return false;
  return row.action.effect === "opens" || typed.any;
}

/**
 * What the switcher shows, as a function of what is typed, what the index answers, the lists of
 * the workspace and the clock. It lives outside React: the screen draws its `view()`.
 *
 * Nothing here asks the server. Titles come from the index in this browser, and everything else
 * is what the workspace already holds.
 */
export class SwitcherModel {
  readonly #titles: TitleSource;
  readonly #clock: Clock;
  readonly #listeners = new Set<() => void>();
  #lists = noLists;
  #text = "";
  #memory: LastRows<Row> = initialRows();
  #announcement = "";
  /** The typing has rested since the last key: from now on the rows are said as they change. */
  #rested = false;
  /** The key of the selected row. `null` until the answer to the last key is there. */
  #selected: Row["key"] | null = null;
  /** What is typed has no answer yet. */
  #pending = false;
  /** An Enter that came before the answer to what was typed, and waits for it. */
  #held: Target | null = null;
  #chosen: (row: Row, target: Target) => void = () => undefined;
  #view: SwitcherView | null = null;
  #stopWake: (() => void) | null = null;
  #stopAnnounce: (() => void) | null = null;

  constructor(titles: TitleSource, clock: Clock = wallClock) {
    this.#titles = titles;
    this.#clock = clock;
  }

  /** Follows the index until the result is called. */
  connect = (): (() => void) => {
    const stop = this.#titles.subscribe(this.#refresh);
    return () => {
      stop();
      this.#stopTimers();
    };
  };

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  view = (): SwitcherView => {
    this.#view ??= this.#draw();
    return this.#view;
  };

  setLists(lists: Lists): void {
    this.#lists = lists;
    this.#refresh();
  }

  /** Whoever opens pages and runs actions: called with the row that was chosen. */
  onChosen(chosen: (row: Row, target: Target) => void): void {
    this.#chosen = chosen;
  }

  /** The rows that can be chosen right now. */
  #choosable(): readonly Row[] {
    const { rows, dimmed, pending } = this.view();
    return dimmed || pending ? [] : rows;
  }

  /**
   * Enter. It opens the selected row. Pressed before the answer to what was typed is there, it
   * waits for that answer and opens its first row: the rows on screen until then belong to another
   * text, and are never opened by it. Without a selected row it does nothing, however often it
   * is pressed: an offer to make a page takes an arrow key or a click first.
   */
  enter(target: Target): void {
    if (this.#pending) {
      this.#held = target;
      return;
    }
    const { rows, selected } = this.view();
    const row = rows.find(({ key }) => key === selected);
    if (row !== undefined) this.#chosen(row, target);
  }

  /** The arrow keys: one step goes around the ends, a longer one stops at them. */
  move(by: number): void {
    const rows = this.#choosable();
    if (rows.length === 0) return;
    const at = rows.findIndex(({ key }) => key === this.view().selected);
    // From no row at all, down is the first one and up the last.
    const from = at === -1 && by < 0 ? rows.length : at;
    const to = Math.abs(by) === 1 ? (from + by + rows.length) % rows.length : from + by;
    this.#selected = rows[Math.min(Math.max(to, 0), rows.length - 1)]?.key ?? null;
    this.#changed();
  }

  /** The pointer is on a row. */
  select(key: Row["key"]): void {
    if (key === this.#selected || !this.#choosable().some((row) => row.key === key)) return;
    this.#selected = key;
    this.#changed();
  }

  /** The box holds `text` now. */
  type(text: string): void {
    this.#text = text;
    const typed = readText(text);
    // Another key is another question: its best answer is selected, once it is there.
    this.#selected = null;
    this.#held = null;
    this.#rested = false;
    this.#apply({ type: "typed", at: this.#clock.now() });
    this.#titles.ask(typed.only === "pages" ? typed.words : "");
    this.#stopAnnounce?.();
    this.#stopAnnounce = this.#clock.after(ANNOUNCE_MS, this.#announce);
    this.#refresh();
  }

  /** The switcher was closed: the next opening starts empty. */
  close(): void {
    this.#stopTimers();
    this.#text = "";
    this.#announcement = "";
    this.#rested = false;
    this.#selected = null;
    this.#held = null;
    this.#titles.ask("");
    this.#apply({ type: "closed" });
    this.#refresh();
  }

  #stopTimers(): void {
    this.#stopWake?.();
    this.#stopAnnounce?.();
    this.#stopWake = null;
    this.#stopAnnounce = null;
  }

  /** The typing has rested. What the rows hold is said now, and again whenever it changes. */
  readonly #announce = (): void => {
    this.#rested = true;
    this.#say();
    this.#changed();
  };

  /**
   * Nothing is said about rows that are not the answer to what is typed: while the titles are
   * still read, "nothing found" would be false, and nobody would hear the rows that follow.
   */
  #say(): void {
    if (!this.#rested || this.#pending) return;
    const { rows, dimmed, nothing } = this.#memory;
    const typed = readText(this.#text);
    if (!typed.any) this.#announcement = "";
    else if (dimmed || nothing || described(rows) === "")
      this.#announcement = this.#nothingFound(typed);
    else this.#announcement = described(rows);
  }

  /** Nothing was found. What is offered in its place is said too: no row is selected to say it. */
  #nothingFound(typed: Typed): string {
    const [offer] = newNamed(typed, this.#lists.offers);
    return offer === undefined ? "Nothing found" : `Nothing found. Arrow down for: ${offer.label}`;
  }

  /**
   * The rows for the text as it is, and whether anything was found for it, or `null` while the
   * index has not answered. The entry that makes a page of the text is no find: it is always there.
   */
  #rowsNow(typed: Typed): { rows: readonly Row[]; found: boolean } | null {
    const { sources, recent, favourites, actions, offers, onScreen } = this.#lists;
    if (!typed.any && typed.only === "pages") {
      if (sources === null) return { rows: [], found: true };
      const rows = switcherRows({ ...noGroups, ...resting(sources, recent, favourites, onScreen) });
      return { rows, found: true };
    }
    const matching = matchingActions(typed, actions);
    if (typed.only === "actions") {
      return { rows: switcherRows({ ...noGroups, actions: matching }), found: matching.length > 0 };
    }
    const { status, answer } = this.#titles.state();
    const withNew = [...matching, ...newNamed(typed, offers)];
    // Without titles the actions are all there is to show, and the note says why.
    if (status === "unavailable") {
      return { rows: switcherRows({ ...noGroups, actions: withNew }), found: true };
    }
    // An answer from titles that are not all read yet is no answer: a page may be missing in it.
    if (status === "loading" || sources === null || answer?.text !== typed.words) return null;
    const pages = foundByTitle(sources, answer.hits);
    return {
      rows: switcherRows({ ...noGroups, pages, actions: withNew }),
      found: pages.length + matching.length > 0,
    };
  }

  /** Something the rows are made of has changed. */
  readonly #refresh = (): void => {
    const typed = readText(this.#text);
    const now = this.#rowsNow(typed);
    this.#pending = now === null;
    if (now !== null) {
      const { rows, found } = now;
      this.#apply(found ? { type: "found", rows } : { type: "none", at: this.#clock.now() });
      this.#settle(rows, typed);
    }
    this.#say();
    this.#changed();
  };

  /**
   * The rows are the answer to what is typed. The selection stays on its row when that is still
   * there, whoever changed the rows; it goes to the first row after a key, and when its own page
   * is gone. It goes there only if that row may be selected by itself (`selectedByItself`): where
   * it may not, no row is selected. An Enter that waited for this answer opens the selected row
   * now.
   */
  #settle(rows: readonly Row[], typed: Typed): void {
    const kept = rows.some(({ key }) => key === this.#selected);
    const first = rows[0];
    if (!kept) {
      this.#selected = first !== undefined && selectedByItself(first, typed) ? first.key : null;
    }
    const held = this.#held;
    this.#held = null;
    const row = rows.find(({ key }) => key === this.#selected);
    if (held !== null && row !== undefined) this.#chosen(row, held);
  }

  #apply(event: RowsEvent<Row>): void {
    this.#memory = lastRows(this.#memory, event);
    this.#stopWake?.();
    this.#stopWake = null;
    const { wakeAt } = this.#memory;
    if (wakeAt === null) return;
    const wait = Math.max(0, wakeAt - this.#clock.now());
    this.#stopWake = this.#clock.after(wait, () => {
      this.#apply({ type: "tick", at: this.#clock.now() });
      this.#changed();
    });
  }

  #changed(): void {
    this.#view = null;
    for (const listener of this.#listeners) listener();
  }

  #note(typed: Typed, rows: readonly Row[]): Note | null {
    const { sources, complete } = this.#lists;
    if (this.#memory.nothing) return "nothing";
    if (typed.only === "actions") return null;
    if (!typed.any) {
      if (sources === null) return "reading";
      return rows.length === 0 ? "empty" : null;
    }
    const { status } = this.#titles.state();
    if (status === "unavailable") return "unavailable";
    if (status === "loading" || sources === null) return "reading";
    return complete ? null : "incomplete";
  }

  #draw(): SwitcherView {
    const { rows, dimmed, nothing } = this.#memory;
    const typed = readText(this.#text);
    const tree = this.#lists.sources?.tree;
    const left = tree === undefined ? rows : withoutGone(rows, (id) => tree.byId.has(id));
    // Nothing was found, and the typing has rested: what is left to do is to make the page.
    const toMake = switcherRows({ ...noGroups, actions: newNamed(typed, this.#lists.offers) });
    const shown = nothing ? toMake : left;
    const choosable = !(dimmed && !nothing) && !this.#pending;
    const kept = shown.some(({ key }) => key === this.#selected) ? this.#selected : null;
    return {
      text: this.#text,
      rows: shown,
      dimmed: dimmed && !nothing,
      selected: choosable ? kept : null,
      pending: this.#pending,
      note: this.#note(typed, shown),
      announcement: this.#announcement,
    };
  }
}
