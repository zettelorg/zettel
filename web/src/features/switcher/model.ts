import type { PageId } from "@/api/types";
import type { Chip, PickerKind } from "@/features/search";

import type { Typed } from "./actions";
import {
  canBeChosen,
  canBeSelected,
  firstByItself,
  localAnswer,
  selectedAfterMore,
  textRows,
} from "./answer";
import { Asked } from "./asked";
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
export * from "./view";

/** How long after the last key a screen reader is told what the list holds. */
export const ANNOUNCE_MS = 500;

/**
 * What the switcher shows, as a function of what is typed, what the index of titles answers, what
 * the server finds in the text of pages, the lists of the workspace and the clock. It lives
 * outside React: the screen draws its `view()`.
 *
 * Titles come from the index in this browser, at once. What the server finds comes later and is
 * put below everything else: it never moves a row.
 *
 * Two rules hold for every kind of row. The selection moves by a key, by the pointer, or because
 * its row is gone, and by nothing else. And Enter waits for everything that belongs to what was
 * typed: the titles, the server's answer where no row is selected, the lists that filters name.
 */
export class SwitcherModel {
  readonly #titles: TitleSource;
  readonly #texts: TextSource | null;
  readonly #clock: Clock;
  readonly #listeners = new Set<() => void>();
  #lists = noLists;
  /** What is asked: the text, the filters, and the one that is being typed. */
  readonly #asked = new Asked();
  /** The person asked for every page found by title, and not only the first few. */
  #allTitles = false;
  /** How many text hits were listed when more were asked for, until those are there. */
  #growing: number | null = null;
  /** No row is selected, and none is to be until a key or the pointer selects one. */
  #none = false;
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
    // A page that was in the tree and is no longer was taken from the reader, or deleted. It
    // goes from every answer that is kept, also from one that is not on screen right now.
    for (const id of before === now ? [] : (this.#texts?.kept() ?? [])) {
      if (before?.byId.has(id) === true && now?.byId.has(id) === false) this.#gone.add(id);
    }
    // Tags and people may arrive after a filter named them: the box is read again, with them.
    const learnt = lists.known !== this.#lists.known && this.#asked.relearn(lists.known);
    this.#lists = lists;
    // An Enter that waited for them goes on waiting, now for the answer to what they made of it.
    if (learnt) this.#ask();
    else this.#refresh();
  }

  /** Whoever opens pages and runs actions: called with the row that was chosen. */
  onChosen(chosen: (row: Row, target: Target) => void): void {
    this.#chosen = chosen;
  }

  /** The rows that can be chosen right now. */
  #choosable(): readonly Row[] {
    const { rows, dimmed, pending } = this.view();
    return dimmed || pending ? [] : rows.filter(canBeSelected);
  }

  /**
   * Enter. It opens the selected row. Pressed before the answer to what was typed is there, it
   * waits for it and opens its first row: the rows on screen until then belong to another text.
   * That holds for the server's answer too, while no row is selected. The wait ends where a
   * written filter was not understood (`#refresh`): what comes then is not what was asked for,
   * and a line says why. With no row selected and nothing to wait for it does nothing.
   */
  enter(target: Target): void {
    const { rows, selected } = this.view();
    const row = this.#pending ? undefined : rows.find(({ key }) => key === selected);
    const waits = this.#pending || (row === undefined && this.#waiting);
    if (waits) this.#held = target;
    // A row that is busy fetching what it was chosen for is not chosen twice.
    else if (row !== undefined && canBeChosen(row)) this.#chosen(row, target);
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

  /** The box holds `text` now, with the caret at `caret`: see `Asked.read`. */
  type(text: string, caret: number = text.length): void {
    this.#edit((asked) => asked.read(text, caret));
  }

  /** Adds a filter: a choice for the one being typed, or one that a button stands for. */
  addChip(chip: Chip): void {
    this.#edit((asked) => asked.addChip(chip));
  }

  /** Takes a filter away, or every one, for whoever found nothing with them. */
  removeChip(key: string | null): void {
    this.#edit((asked) => (key === null ? asked.clearChips() : asked.removeChip(key)));
  }

  /** Backspace at the start of the box takes the last filter away. */
  removeLastChip(): void {
    if (this.#asked.chips.length > 0) this.#edit((asked) => asked.removeLastChip());
  }

  /** Begins a filter of this kind at the end of the text, as if its name had been typed. */
  startFilter(kind: PickerKind): void {
    this.#edit((asked) => asked.startFilter(kind));
  }

  /** Escape: takes back the filter that is being typed, and nothing else. `false` if none is. */
  cancelFilter(): boolean {
    const open = this.#asked.open !== null;
    if (open) this.#edit((asked) => asked.cancelOpen());
    return open;
  }

  /**
   * The person changed what is asked, by a key or a filter. That is another question: its best
   * answer is selected once it is there, and an Enter that waited for the last one is forgotten.
   */
  #edit(change: (asked: Asked) => void): void {
    change(this.#asked);
    this.#selected = null;
    this.#held = null;
    this.#rested = false;
    this.#allTitles = false;
    this.#growing = null;
    this.#none = false;
    this.#apply({ type: "typed", at: this.#clock.now() });
    this.#stopAnnounce?.();
    this.#stopAnnounce = this.#clock.after(ANNOUNCE_MS, this.#announce);
    this.#ask();
  }

  /** Asks for what is asked now: this browser's index of titles, and the server. */
  #ask(): void {
    const asked = this.#asked;
    this.#titles.ask(asked.local() && !asked.waits() ? asked.typed().words : "");
    this.#texts?.ask(this.#question());
    this.#refresh();
  }

  /** What the server is asked, or `null` when it is asked nothing. */
  #question() {
    return this.#texts === null ? null : this.#asked.question();
  }

  /** An input method is putting a word together, or has finished one. */
  composing(now: boolean): void {
    this.#texts?.composing(now);
  }

  /** A row that asks for more was chosen: the other titles, or the next part of the text hits. */
  more(key: `more:${"pages" | "text"}`): void {
    if (key === "more:text") {
      // The selection stays on the row until the part is there, and then goes to its first page.
      this.#growing = this.view().rows.filter((row) => row.kind === "text").length;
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

  /** The part that "More results" asked for is there, or did not come: `selectedAfterMore`. */
  #grown(rows: readonly Row[]): void {
    const had = this.#growing;
    if (had === null || this.#texts?.state().more === true) return;
    this.#growing = null;
    this.#selected = selectedAfterMore(rows, had, this.#selected);
    // With nothing to select in its place, the top of the list is not where somebody was.
    this.#none = this.#selected === null;
  }

  /** The switcher was closed: the next opening starts empty. */
  close(): void {
    this.#stopTimers();
    this.#asked.close();
    this.#gone = new Set();
    this.#allTitles = false;
    this.#growing = null;
    this.#announcement = "";
    this.#rested = false;
    this.#selected = null;
    this.#held = null;
    this.#titles.ask("");
    this.#texts?.ask(null);
    this.#texts?.forget();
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
    const typed = this.#asked.typed();
    const question = this.#question();
    const local = localAnswer({
      typed,
      lists: this.#lists,
      titles: this.#titles.state(),
      open: this.#asked.open,
      waits: this.#asked.waits(),
      filtered: this.#asked.chips.length > 0,
      asked: question !== null,
      all: this.#allTitles,
    });
    this.#pending = local === null;
    // An Enter that waits ends where a written filter turns out not to be one.
    if (this.#asked.unread.length > 0) this.#held = null;
    // While a list that a filter names is on its way nothing was looked for, or found.
    if (this.#asked.waits()) this.#apply({ type: "waiting" });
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
      this.#grown(rows);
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
    const kept = rows.some((row) => row.key === this.#selected && canBeSelected(row));
    if (!kept && !this.#none) this.#selected = firstByItself(rows, typed)?.key ?? null;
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
      // That nothing was found is said now, if the typing had rested before the list knew it.
      this.#say();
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
      asked: this.#asked,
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
