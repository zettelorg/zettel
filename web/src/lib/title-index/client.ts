import { onErase } from "../erasers";
import type { FromWorker, IndexPort, TitleColumns, TitleHit, VisitInput } from "./protocol";

/** What the index needs to know of a page. A node of the tree is one. */
export interface Titled<Id> {
  readonly id: Id;
  readonly title: string;
  readonly updated_at: string;
  /** The page it is in, or `null` at the top of a space. */
  readonly above: Id | null;
  /** What else it is called. */
  readonly names: readonly string[];
}

/**
 * `loading` until every title is in the index for the first time. `unavailable` when the browser
 * cannot run the matcher or it broke: titles cannot be searched then, and nothing else is lost.
 */
export type IndexStatus = "loading" | "ready" | "unavailable";

/** The hits for `text`, the best first, as the matcher ordered them. */
export interface TitleAnswer<Id> {
  text: string;
  hits: readonly TitleHit<Id>[];
}

export interface IndexState<Id> {
  status: IndexStatus;
  /** The answer to the last question that has one, or `null` when nothing is asked. */
  answer: TitleAnswer<Id> | null;
  /** How many titles the index held when it was last loaded. */
  titles: number;
}

/** How many titles are sent at once, so that copying them never holds up the page. */
export const PART = 5000;

const pause = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function columns<Id>(rows: readonly Titled<Id>[]): TitleColumns<Id> {
  return {
    ids: rows.map(({ id }) => id),
    titles: rows.map(({ title }) => title),
    edited: rows.map(({ updated_at }) => updated_at),
    above: rows.map(({ above }) => above),
    names: rows.map(({ names }) => [...names]),
  };
}

/**
 * The page's side of the title index. It sends titles to a worker and asks it questions; only the
 * answer to the last question is kept. Whatever changes the index asks that question again.
 *
 * It ends with `close()`, and when the person's data is erased from this browser.
 */
export class TitleSearch<Id extends string> {
  readonly #port: IndexPort<Id> | null;
  readonly #listeners = new Set<() => void>();
  readonly #forget: () => void;
  #state: IndexState<Id> = { status: "loading", answer: null, titles: 0 };
  /** The last question, with the number its answer will carry. */
  #asked: { number: number; text: string } | null = null;
  #questions = 0;
  /** Counts the calls of `load`: a newer one ends the sending of an older one. */
  #loads = 0;
  #sending = false;
  /** Changes that came while titles were being sent. They follow the last part. */
  #queued: { changed: readonly Titled<Id>[]; removed: readonly Id[] }[] = [];
  #closed = false;

  constructor(spawn: () => IndexPort<Id>) {
    this.#port = this.#open(spawn);
    this.#forget = onErase(() => {
      this.close();
    });
  }

  #open(spawn: () => IndexPort<Id>): IndexPort<Id> | null {
    try {
      const port = spawn();
      port.listen(this.#hear, this.#fail);
      return port;
    } catch {
      // A browser without workers, or one that refuses this one.
      this.#state = { ...this.#state, status: "unavailable" };
      return null;
    }
  }

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  state = (): IndexState<Id> => this.#state;

  #set(change: Partial<IndexState<Id>>): void {
    this.#state = { ...this.#state, ...change };
    for (const listener of this.#listeners) listener();
  }

  readonly #hear = (message: FromWorker<Id>): void => {
    if (this.#closed) return;
    switch (message.type) {
      case "hits":
        // An answer to an older question says nothing about what is typed now.
        if (this.#asked?.number !== message.number) return;
        this.#set({ answer: { text: this.#asked.text, hits: message.hits } });
        return;
      case "loaded":
        this.#set({ status: "ready", titles: message.titles });
        return;
      case "failed":
        this.#fail();
        return;
    }
  };

  readonly #fail = (): void => {
    if (this.#closed) return;
    this.#port?.close();
    this.#asked = null;
    this.#set({ status: "unavailable", answer: null });
  };

  get #usable(): boolean {
    return !this.#closed && this.#port !== null && this.#state.status !== "unavailable";
  }

  /**
   * Puts the titles of these pages in place of all it had. They are sent in parts, between other
   * work, and `read` is asked about each page only when its part is sent.
   */
  load<Page>(pages: readonly Page[], read: (page: Page) => Titled<Id>): void {
    this.#loads += 1;
    this.#queued = [];
    // What was found among the titles of before says nothing about these.
    if (this.#state.answer !== null) this.#set({ answer: null });
    void this.#send(pages, read, this.#loads);
  }

  async #send<Page>(
    rows: readonly Page[],
    read: (page: Page) => Titled<Id>,
    load: number,
  ): Promise<void> {
    this.#sending = true;
    for (let at = 0; at === 0 || at < rows.length; at += PART) {
      if (at > 0) await pause();
      if (load !== this.#loads || !this.#usable) return;
      const more = at + PART < rows.length;
      const part = columns(rows.slice(at, at + PART).map(read));
      this.#port?.post({ type: "replace", first: at === 0, more, ...part });
    }
    this.#sending = false;
    for (const { changed, removed } of this.#queued.splice(0)) this.#postPatch(changed, removed);
    this.#askAgain();
  }

  /** Adds or replaces the titles of `changed`, and takes away those of `removed`. */
  patch(changed: readonly Titled<Id>[], removed: readonly Id[]): void {
    if (!this.#usable || (changed.length === 0 && removed.length === 0)) return;
    if (this.#sending) {
      this.#queued.push({ changed, removed });
      return;
    }
    this.#postPatch(changed, removed);
    this.#askAgain();
  }

  #postPatch(changed: readonly Titled<Id>[], removed: readonly Id[]): void {
    this.#port?.post({ type: "patch", changed: columns(changed), removed: [...removed] });
  }

  /** What the person opened and marked, which moves those pages up among equal matches. */
  personal(recent: readonly VisitInput<Id>[], favourites: readonly Id[]): void {
    if (!this.#usable) return;
    const visits = recent.map(({ page_id, visited_at, score_milli }) => ({
      page_id,
      visited_at,
      score_milli,
    }));
    this.#port?.post({ type: "personal", recent: visits, favourites: [...favourites] });
    this.#askAgain();
  }

  /**
   * Asks for the pages whose titles match `text`. The answer comes as `state().answer`, unless
   * another question was asked meanwhile. Empty text asks nothing, and forgets the last answer.
   */
  ask(text: string): void {
    if (text.trim() === "" || !this.#usable) {
      this.#asked = null;
      if (this.#state.answer !== null) this.#set({ answer: null });
      return;
    }
    if (this.#asked?.text === text) return;
    this.#post(text);
  }

  #post(text: string): void {
    this.#questions += 1;
    this.#asked = { number: this.#questions, text };
    this.#port?.post({ type: "query", number: this.#questions, text });
  }

  /** The index has changed: what was asked last may have another answer now. */
  #askAgain(): void {
    if (this.#asked !== null && this.#usable) this.#post(this.#asked.text);
  }

  /** Ends the worker. Nothing is heard of it after this. */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#forget();
    this.#port?.close();
    this.#asked = null;
    this.#queued = [];
    this.#state = { status: this.#state.status, answer: null, titles: 0 };
  }
}
