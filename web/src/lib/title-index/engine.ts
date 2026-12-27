import type { FromWorker, TitleColumns, TitleHit, ToWorker, VisitInput } from "./protocol";
import type { TitleIndex, TitleRow, Visit } from "./wasm/zettel_find.js";

/** The parts of the compiled matcher that the engine makes things with. */
export interface Matcher {
  TitleIndex: new () => TitleIndex;
  TitleRow: new (
    number: number,
    title: string,
    names: string[],
    age: number,
    above: number | undefined,
  ) => TitleRow;
  Visit: new (number: number, score_milli: number, since: number) => Visit;
}

/**
 * How many rows go into the index in one step. Giving it all at once costs a quarter more memory
 * while it is built.
 */
const STEP = 5000;
const DAY = 86_400_000;

/** Whole days from a time of the server until `now`. A time that cannot be read counts as now. */
function daysSince(time: string, now: number): number {
  const days = Math.floor((now - Date.parse(time)) / DAY);
  return Number.isFinite(days) ? Math.max(0, days) : 0;
}

const none = (): TitleColumns<string> => ({
  ids: [],
  titles: [],
  edited: [],
  above: [],
  names: [],
});

/**
 * The worker's side: the index of titles, and which page each of its rows is. A row's number is
 * the place of its page in `#pages`, so a hit is turned into an id by looking it up.
 *
 * While the parts of a `replace` arrive nothing is answered: the last question waits, and is
 * answered when all titles are in.
 */
export class Engine {
  readonly #matcher: Matcher;
  readonly #now: () => number;
  readonly #index: TitleIndex;
  /** The page of each row. `null` is a row whose page is gone, free for the next new page. */
  #pages: (string | null)[] = [];
  readonly #numbers = new Map<string, number>();
  readonly #free: number[] = [];
  /** The parts of a `replace` that is not complete yet. */
  #arriving: TitleColumns<string> | null = null;
  #waiting: { number: number; text: string } | null = null;
  /** Changes that came between the parts of a `replace`. */
  #later: { changed: TitleColumns<string>; removed: readonly string[] }[] = [];
  #recent: readonly VisitInput<string>[] = [];
  #favourites: readonly string[] = [];

  constructor(matcher: Matcher, now: () => number = Date.now) {
    this.#matcher = matcher;
    this.#now = now;
    this.#index = new matcher.TitleIndex();
  }

  /** Takes one message of the page, and returns what to send back. */
  handle(message: ToWorker<string>): FromWorker<string>[] {
    switch (message.type) {
      case "replace":
        return this.#replace(message);
      case "patch":
        this.#patch(message.changed, message.removed);
        return [];
      case "personal":
        this.#recent = message.recent;
        this.#favourites = message.favourites;
        this.#applyPersonal();
        return [];
      case "query":
        if (this.#arriving === null) return [this.#answer(message.number, message.text)];
        this.#waiting = { number: message.number, text: message.text };
        return [];
    }
  }

  #replace(part: ToWorker<string> & { type: "replace" }): FromWorker<string>[] {
    if (part.first) this.#later = [];
    const arriving = part.first || this.#arriving === null ? none() : this.#arriving;
    for (const id of part.ids) arriving.ids.push(id);
    for (const title of part.titles) arriving.titles.push(title);
    for (const time of part.edited) arriving.edited.push(time);
    for (const id of part.above) arriving.above.push(id);
    for (const names of part.names) arriving.names.push(names);
    this.#arriving = arriving;
    if (part.more) return [];
    this.#arriving = null;
    this.#build(arriving);
    for (const { changed, removed } of this.#later.splice(0)) this.#patch(changed, removed);
    const waiting = this.#waiting;
    this.#waiting = null;
    const loaded: FromWorker<string> = { type: "loaded", titles: this.#numbers.size };
    return waiting === null ? [loaded] : [loaded, this.#answer(waiting.number, waiting.text)];
  }

  /**
   * Numbers the pages in the order of their ids, which is how the matcher orders equal scores, and
   * then gives it the rows: each names the row of the page it is in, which has its number by then.
   */
  #build(columns: TitleColumns<string>): void {
    const { ids } = columns;
    const order = ids.map((_, at) => at).sort((a, b) => compare(ids[a], ids[b]));
    this.#pages = [];
    this.#numbers.clear();
    this.#free.length = 0;
    const places: number[] = [];
    for (const at of order) {
      const id = ids[at];
      if (id === undefined || this.#numbers.has(id)) continue;
      this.#numbers.set(id, this.#pages.push(id) - 1);
      places.push(at);
    }
    const now = this.#now();
    let rows: TitleRow[] = [];
    let steps = 0;
    for (const at of places) {
      rows.push(this.#row(columns, at, now));
      if (rows.length < STEP) continue;
      this.#feed(rows, steps);
      steps += 1;
      rows = [];
    }
    if (steps === 0 || rows.length > 0) this.#feed(rows, steps);
    this.#applyPersonal();
  }

  /** The first step takes the place of what the index had, and the others add to it. */
  #feed(rows: TitleRow[], step: number): void {
    if (step === 0) this.#index.replace(rows);
    else this.#index.patch(rows, []);
  }

  /** The row of the page at `at` of the columns, which has its number already. */
  #row(columns: TitleColumns<string>, at: number, now: number): TitleRow {
    const { ids, titles, edited, above, names } = columns;
    const number = this.#numbers.get(ids[at] ?? "") ?? 0;
    const parent = above[at];
    return new this.#matcher.TitleRow(
      number,
      titles[at] ?? "",
      names[at] ?? [],
      daysSince(edited[at] ?? "", now),
      parent == null ? undefined : this.#numbers.get(parent),
    );
  }

  #patch(changed: TitleColumns<string>, removed: readonly string[]): void {
    // What changes while the parts arrive is not in them: it follows once the index is built.
    if (this.#arriving !== null) {
      this.#later.push({ changed, removed });
      return;
    }
    const now = this.#now();
    const numbers: number[] = [];
    for (const id of removed) {
      const number = this.#numbers.get(id);
      if (number === undefined) continue;
      this.#numbers.delete(id);
      this.#pages[number] = null;
      this.#free.push(number);
      numbers.push(number);
    }
    // Every page has its row before one is made: a page can be put into another of the same change.
    for (const id of changed.ids) this.#numberOf(id);
    const rows = changed.ids.map((_, at) => this.#row(changed, at, now));
    this.#index.patch(rows, Uint32Array.from(numbers));
    this.#applyPersonal();
  }

  /** The row of a page: its own, or for a new page one that is free. */
  #numberOf(id: string): number {
    const known = this.#numbers.get(id);
    if (known !== undefined) return known;
    const number = this.#free.pop() ?? this.#pages.length;
    this.#pages[number] = id;
    this.#numbers.set(id, number);
    return number;
  }

  /** The matcher keeps what is personal by row, and rows change hands: it is told anew each time. */
  #applyPersonal(): void {
    if (this.#arriving !== null) return;
    const now = this.#now();
    const visits = this.#recent.flatMap(({ page_id, visited_at, score_milli }) => {
      const number = this.#numbers.get(page_id);
      if (number === undefined) return [];
      return [new this.#matcher.Visit(number, score_milli, daysSince(visited_at, now))];
    });
    const favourites = this.#favourites.flatMap((id) => this.#numbers.get(id) ?? []);
    this.#index.personal(visits, Uint32Array.from(favourites));
  }

  #answer(number: number, text: string): FromWorker<string> {
    const hits: TitleHit<string>[] = [];
    for (const hit of this.#index.search(text)) {
      const id = this.#pages[hit.number];
      // A hit is the matcher's own object: what it holds is copied, and it is given back.
      if (id != null) {
        hits.push({ id, name: hit.name ?? null, marks: [...hit.marks], guessed: hit.guessed });
      }
      hit.free();
    }
    return { type: "hits", number, hits };
  }
}

function compare(a = "", b = ""): number {
  if (a < b) return -1;
  return a > b ? 1 : 0;
}
