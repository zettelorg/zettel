import type { Favorite, PageId, RecentPage } from "@/api/types";
import type { Sources } from "@/features/home";
import type { IndexState } from "@/lib/title-index";

import { matchingActions, readText, type Action, type Typed } from "./actions";
import { foundByTitle, resting } from "./found";
import { initialRows, lastRows, type LastRows, type RowsEvent } from "./last-rows";
import { switcherRows, withoutGone, type Groups, type Row } from "./rows";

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
  onScreen: null,
  complete: true,
};
const noGroups: Groups = { recent: [], favourites: [], pages: [], actions: [] };

const counted = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;

/** "4 pages, 1 action": what a screen reader is told about the rows. */
export function described(rows: readonly Row[]): string {
  const actions = rows.filter((row) => row.kind === "action").length;
  const pages = rows.length - actions;
  const parts = [
    ...(pages > 0 ? [counted(pages, "page")] : []),
    ...(actions > 0 ? [counted(actions, "action")] : []),
  ];
  return parts.join(", ");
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

  /** The box holds `text` now. */
  type(text: string): void {
    this.#text = text;
    const typed = readText(text);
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

  readonly #announce = (): void => {
    const { rows, dimmed, nothing } = this.#memory;
    const said = readText(this.#text).any ? described(rows) : "";
    this.#announcement = dimmed || nothing || said === "" ? this.#nothingSaid() : said;
    this.#changed();
  };

  #nothingSaid(): string {
    return readText(this.#text).any ? "Nothing found" : "";
  }

  /** The rows for the text as it is, or `null` while the index has not answered it. */
  #rowsNow(typed: Typed): readonly Row[] | null {
    const { sources, recent, favourites, actions, onScreen } = this.#lists;
    if (!typed.any && typed.only === "pages") {
      if (sources === null) return [];
      return switcherRows({ ...noGroups, ...resting(sources, recent, favourites, onScreen) });
    }
    const matching = matchingActions(typed, actions);
    if (typed.only === "actions") return switcherRows({ ...noGroups, actions: matching });
    const { status, answer } = this.#titles.state();
    if (status === "unavailable") return switcherRows({ ...noGroups, actions: matching });
    if (sources === null || answer?.text !== typed.words) return null;
    const pages = foundByTitle(sources, answer.hits);
    return switcherRows({ ...noGroups, pages, actions: matching });
  }

  /** Something the rows are made of has changed. */
  readonly #refresh = (): void => {
    const typed = readText(this.#text);
    const rows = this.#rowsNow(typed);
    if (rows !== null) {
      // Without titles an empty list is all there is to show, and the note says why.
      const answered = rows.length > 0 || !typed.any || this.#withoutTitles(typed);
      this.#apply(answered ? { type: "found", rows } : { type: "none", at: this.#clock.now() });
    }
    this.#changed();
  };

  #withoutTitles(typed: Typed): boolean {
    return typed.only === "pages" && this.#titles.state().status === "unavailable";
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
    const tree = this.#lists.sources?.tree;
    const left = tree === undefined ? rows : withoutGone(rows, (id) => tree.byId.has(id));
    const shown = nothing ? [] : left;
    return {
      text: this.#text,
      rows: shown,
      dimmed: dimmed && !nothing,
      note: this.#note(readText(this.#text), shown),
      announcement: this.#announcement,
    };
  }
}
