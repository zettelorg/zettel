import type { PageId } from "@/api/types";
import {
  parseShorthand,
  withChips,
  worthAsking,
  type Chip,
  type OpenFilter,
  type PickerKind,
  type TextQuestion,
} from "@/features/search";

import { readText, type Typed } from "./actions";
import { canBeChosen, firstByItself, localAnswer, textRows } from "./answer";
import { announcementFor, viewOf, type Shown } from "./draw";
import { initialRows, lastRows, type LastRows, type RowsEvent } from "./last-rows";
import type { Row } from "./rows";
import {
  noLists,
  wallClock,
  type Clock,
  type Lists,
  type SwitcherView,
  type Target,
  type TextSource,
  type TitleSource,
} from "./view";

export { selectedByItself, TITLES_SHOWN } from "./answer";
export type {
  Clock,
  Lists,
  Note,
  SwitcherView,
  Target,
  TextNote,
  TextSource,
  TitleSource,
} from "./view";

/** How long after the last key a screen reader is told what the list holds. */
export const ANNOUNCE_MS = 500;
/** How many filters a search takes. */
const MOST_CHIPS = 20;

/**
 * What the switcher shows, as a function of what is typed, what the index of titles answers, what
 * the server finds in the text of pages, the lists of the workspace and the clock. It lives
 * outside React: the screen draws its `view()`.
 *
 * Titles come from the index in this browser, at once. What the server finds comes later and is
 * put below everything else: it never moves a row, and never takes the selection from one.
 */
export class SwitcherModel {
  readonly #titles: TitleSource;
  readonly #texts: TextSource | null;
  readonly #clock: Clock;
  readonly #listeners = new Set<() => void>();
  #lists = noLists;
  /** What the box holds. */
  #text = "";
  /** The same without a filter that is being typed at its end: what is looked for. */
  #words = "";
  #open: OpenFilter | null = null;
  #chips: readonly Chip[] = [];
  /** The person asked for every page found by title, and not only the first few. */
  #allTitles = false;
  /** The pages that left the workspace's tree while the list was open. */
  #gone = new Set<PageId>();
  #memory: LastRows<Row> = initialRows();
  #announcement = "";
  /** The typing has rested since the last key: from now on the rows are said as they change. */
  #rested = false;
  /** The key of the selected row. `null` until the answer to the last key is there. */
  #selected: Row["key"] | null = null;
  /** What is typed has no answer yet from this browser's own index. */
  #pending = false;
  /** The server has not answered what is typed yet. */
  #waiting = false;
  /** An Enter that came before the answer to what was typed, and waits for it. */
  #held: Target | null = null;
  #chosen: (row: Row, target: Target) => void = () => undefined;
  #view: SwitcherView | null = null;
  #stopWake: (() => void) | null = null;
  #stopAnnounce: (() => void) | null = null;

  constructor(titles: TitleSource, clock: Clock = wallClock, texts: TextSource | null = null) {
    this.#titles = titles;
    this.#clock = clock;
    this.#texts = texts;
  }

  /** Follows the index and the server's answers until the result is called. */
  connect = (): (() => void) => {
    const stops = [this.#titles.subscribe(this.#refresh), this.#texts?.subscribe(this.#refresh)];
    return () => {
      for (const stop of stops) stop?.();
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
    const [before, now] = [this.#lists.sources?.tree, lists.sources?.tree];
    // A page that was in the tree and is no longer was taken from the reader, or deleted.
    for (const { page } of this.#texts?.state().answer?.hits ?? []) {
      if (before?.byId.has(page.id) === true && now?.byId.has(page.id) === false) {
        this.#gone.add(page.id);
      }
    }
    // Tags and people are asked for when a filter first names them, and may come after it was
    // written out: what is in the box is read again, with them.
    const learnt = lists.known !== this.#lists.known;
    this.#lists = lists;
    if (learnt && parseShorthand(this.#text, lists.known.lookup).chips.length > 0) {
      this.type(this.#text);
    } else this.#refresh();
  }

  /** Whoever opens pages and runs actions: called with the row that was chosen. */
  onChosen(chosen: (row: Row, target: Target) => void): void {
    this.#chosen = chosen;
  }

  /** The rows that can be chosen right now. */
  #choosable(): readonly Row[] {
    const { rows, dimmed, pending } = this.view();
    return dimmed || pending ? [] : rows.filter(canBeChosen);
  }

  /**
   * Enter. It opens the selected row. Pressed before the answer to what was typed is there, it
   * waits for it and opens its first row: the rows on screen until then belong to another text.
   * That holds for the server's answer too, while no row is selected. With no row selected and
   * nothing to wait for it does nothing: an offer to make a page takes an arrow key or a click.
   */
  enter(target: Target): void {
    if (this.#pending) {
      this.#held = target;
      return;
    }
    const { rows, selected } = this.view();
    const row = rows.find(({ key }) => key === selected);
    if (row !== undefined) this.#chosen(row, target);
    else if (this.#waiting) this.#held = target;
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
    // Whoever chooses a row is not waiting for another one.
    this.#held = null;
    this.#changed();
  }

  /** The pointer is on a row. */
  select(key: Row["key"]): void {
    if (key === this.#selected || !this.#choosable().some((row) => row.key === key)) return;
    this.#selected = key;
    this.#held = null;
    this.#changed();
  }

  /** What is looked for: words for titles and text, or after a `>` words for actions. */
  #typed(): Typed {
    return readText(this.#words);
  }

  /** What the server is asked, or `null` when it is asked nothing. */
  #question(): TextQuestion | null {
    if (this.#texts === null || this.#open !== null || this.#typed().only !== "pages") return null;
    const question = { text: this.#words, filters: this.#chips.map(({ filter }) => filter) };
    return worthAsking(question) ? question : null;
  }

  /**
   * The box holds `text` now. A filter that is written out in it becomes a chip, and leaves the
   * text; one that is being typed at its end stays, and the rows offer what it can become.
   */
  type(text: string): void {
    const plain = { text, chips: [], open: null };
    const { lookup } = this.#lists.known;
    const read = readText(text).only === "actions" ? plain : parseShorthand(text, lookup);
    this.#open = read.open;
    // Where a filter was taken out, the space that stood before the words goes with it.
    this.#words = read.chips.length > 0 ? read.text.trimStart() : read.text;
    this.#text = this.#words + (read.open?.raw ?? "");
    this.#chips = withChips(this.#chips, read.chips).slice(0, MOST_CHIPS);
    const typed = this.#typed();
    // Another key is another question: its best answer is selected, once it is there.
    this.#selected = null;
    this.#held = null;
    this.#rested = false;
    this.#allTitles = false;
    this.#apply({ type: "typed", at: this.#clock.now() });
    const local = typed.only === "pages" && this.#open === null && this.#chips.length === 0;
    this.#titles.ask(local ? typed.words : "");
    this.#texts?.ask(this.#question());
    this.#stopAnnounce?.();
    this.#stopAnnounce = this.#clock.after(ANNOUNCE_MS, this.#announce);
    this.#refresh();
  }

  /** An input method is putting a word together, or has finished one. */
  composing(now: boolean): void {
    this.#texts?.composing(now);
  }

  /** Adds a filter: one of the choices for what is being typed, or one that a button stands for. */
  addChip(chip: Chip): void {
    this.#chips = withChips(this.#chips, [chip]).slice(0, MOST_CHIPS);
    this.type(this.#words);
  }

  removeChip(key: string): void {
    this.#chips = this.#chips.filter((chip) => chip.key !== key);
    this.type(this.#text);
  }

  /** Takes every filter away, for whoever found nothing with them. */
  clearChips(): void {
    this.#chips = [];
    this.type(this.#text);
  }

  /** Backspace at the start of the box takes the last filter away. */
  removeLastChip(): void {
    const last = this.#chips.at(-1);
    if (last !== undefined) this.removeChip(last.key);
  }

  /** Begins a filter of this kind at the end of the text, as if its name had been typed. */
  startFilter(kind: PickerKind): void {
    const before = this.#words === "" || /\s$/.test(this.#words) ? this.#words : `${this.#words} `;
    this.type(`${before}${kind}:`);
  }

  /** A row that asks for more was chosen: the rest of the titles, or the next part of the text hits. */
  more(key: `more:${"pages" | "text"}`): void {
    if (key === "more:text") {
      void this.#texts?.more();
      return;
    }
    const rows = this.view().rows.filter((row) => row.kind === "page");
    this.#allTitles = true;
    this.#refresh();
    // The first of the pages that were not shown takes the place of the row that asked for them.
    this.#selected =
      this.view().rows.filter((row) => row.kind === "page")[rows.length]?.key ?? null;
    this.#changed();
  }

  /** The switcher was closed: the next opening starts empty. */
  close(): void {
    this.#stopTimers();
    this.#text = "";
    this.#words = "";
    this.#open = null;
    this.#chips = [];
    this.#gone = new Set();
    this.#allTitles = false;
    this.#announcement = "";
    this.#rested = false;
    this.#selected = null;
    this.#held = null;
    this.#titles.ask("");
    this.#texts?.ask(null);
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

  /** Something the rows are made of has changed. */
  readonly #refresh = (): void => {
    const typed = this.#typed();
    const question = this.#question();
    const local = localAnswer({
      typed,
      lists: this.#lists,
      titles: this.#titles.state(),
      open: this.#open,
      filtered: this.#chips.length > 0,
      asked: question !== null,
      all: this.#allTitles,
    });
    this.#pending = local === null;
    if (local !== null) {
      const listed = new Set<string>(local.rows.map(({ key }) => key));
      const state = this.#texts?.state();
      const text =
        state === undefined
          ? { rows: [], fresh: 0, waiting: false }
          : textRows({ question, state, listed, gone: this.#gone });
      this.#waiting = text.waiting;
      const rows = [...local.rows, ...text.rows];
      if (local.found || text.fresh > 0) this.#apply({ type: "found", rows });
      // While the server still looks, it is too early to say that nothing was found.
      else if (text.waiting) this.#apply({ type: "waiting" });
      else this.#apply({ type: "none", at: this.#clock.now() });
      this.#settle(rows, typed);
    }
    this.#say();
    this.#changed();
  };

  /**
   * The rows are the answer to what is typed, or the part of it that is there. The selection
   * stays on its row when that is still there, whoever changed the rows. After a key, and when
   * its page is gone, it goes to the first row that may be selected by itself (`firstByItself`).
   * An Enter that waited opens that row now, or waits on while the server may still find one.
   */
  #settle(rows: readonly Row[], typed: Typed): void {
    const kept = rows.some((row) => row.key === this.#selected && canBeChosen(row));
    if (!kept) this.#selected = firstByItself(rows, typed)?.key ?? null;
    const row = rows.find(({ key }) => key === this.#selected);
    if (row === undefined && this.#waiting) return;
    const held = this.#held;
    this.#held = null;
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

  /** Everything a drawing or a sentence is made of. */
  #shown(): Shown {
    return {
      text: this.#text,
      typed: this.#typed(),
      open: this.#open,
      chips: this.#chips,
      lists: this.#lists,
      titles: this.#titles.state(),
      texts: this.#texts?.state() ?? null,
      question: this.#question(),
      memory: this.#memory,
      gone: this.#gone,
      selected: this.#selected,
      pending: this.#pending,
    };
  }

  /**
   * Nothing is said about rows that are not the answer to what is typed: while the titles are
   * still read, or the server still looks, "nothing found" would be false, and nobody would hear
   * the rows that follow. So there is one thing to hear, when everything is there.
   */
  #say(): void {
    if (!this.#rested || this.#pending || this.#waiting) return;
    this.#announcement = announcementFor(this.#shown());
  }

  #draw(): SwitcherView {
    return { ...viewOf(this.#shown()), announcement: this.#announcement };
  }
}
