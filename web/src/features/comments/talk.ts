import type { PageId, ThreadId } from "@/api/types";
import type { AskedBy, CommentedText, MarkedWords, ShownThreads, TextComments } from "@/editor";

import { outbox } from "./outbox";

/** What the text asks of the comments. */
interface Asks {
  write: (words: MarkedWords) => void;
  open: (thread: ThreadId, by: AskedBy) => void;
}

const NOTHING: ShownThreads = {
  mayWrite: false,
  lookOf: () => "quiet",
  doing: { is: "nothing" },
};

/**
 * The one thing that the text of a page and its comments share, for as long as the page is shown.
 * The text and the panel come and go: whichever is there is asked, and what is asked of one that
 * is not there is not done.
 */
export class Talk implements TextComments {
  readonly #listeners = new Set<() => void>();
  readonly #page: PageId;
  readonly #asks: Asks;
  #shown = NOTHING;
  #text: CommentedText | null = null;

  constructor(page: PageId, asks: Asks) {
    this.#page = page;
    this.#asks = asks;
  }

  shown = (): ShownThreads => this.#shown;

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  write = (words: MarkedWords): void => this.#asks.write(words);

  open = (thread: ThreadId, by: AskedBy): void => this.#asks.open(thread, by);

  attach = (text: CommentedText): (() => void) => {
    this.#text = text;
    // A comment that waits for the page asks the text where its words are, whatever the panel shows.
    const gone = outbox.textIs(this.#page, text);
    return () => {
      gone();
      if (this.#text === text) this.#text = null;
    };
  };

  /** Tells the text what it shows of the threads from now on. */
  tell(shown: ShownThreads): void {
    this.#shown = shown;
    for (const listener of [...this.#listeners]) listener();
  }

  /** The text, while it is on the screen. */
  get text(): CommentedText | null {
    return this.#text;
  }
}
