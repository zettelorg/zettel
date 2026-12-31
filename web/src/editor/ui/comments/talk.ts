import type { DocAnchor, ThreadId } from "@/api/types";

import type { Letters } from "../../collab/followed";

/**
 * What the text of a page and the comments on it tell each other. The text stores a mark with the
 * id of a thread and knows nothing else of comments; the comments know their threads and nothing
 * of the text. Whoever shows both gives the two one `TextComments`.
 */

/** Words that somebody has marked to say something about them, followed while others write. */
export interface MarkedWords {
  /** What they say, or their beginning: one line, to show what the comment is about. */
  quote: string;
  /** The letters themselves. Where they are now is asked of the page (`placeOfLetters`). */
  letters: Letters;
}

/** How a thread was asked for: with the mouse the caret stays in the text, with a key the focus goes to the thread. */
export type AskedBy = "press" | "key";

/** What this person is doing with the comments: never two of these at a time. */
export type Doing =
  | { is: "nothing" }
  | { is: "reading"; thread: ThreadId }
  /** They write a comment about these words, which has no thread yet. */
  | { is: "writing"; words: MarkedWords };

/**
 * How the words of one thread look. `quiet`: like any others, because the thread is resolved, or
 * gone, or not one that this person can read. `open`: they stand out. `read`: they stand out most.
 */
export type WordsLook = "quiet" | "open" | "read";

/** What the text shows of the threads, as it is now. */
export interface ShownThreads {
  /** Whether this person may start a thread. */
  mayWrite: boolean;
  lookOf: (thread: ThreadId) => WordsLook;
  doing: Doing;
}

/** The text, for the comments beside it. */
export interface CommentedText {
  /** Goes to the words of a thread. `false` when the page has none. */
  show: (thread: ThreadId) => boolean;
  /** The two ends of the words as they are now, for the server. `null` when the words are gone. */
  placesOf: (words: MarkedWords) => { start: DocAnchor; end: DocAnchor } | null;
  /** Gives the keyboard back to the text, with the words marked if they are there still. */
  backTo: (words: MarkedWords) => void;
}

/** The comments, for the text beside them. Keep it the same object for as long as the page is shown. */
export interface TextComments {
  /** The same object until something of it changes. */
  shown: () => ShownThreads;
  subscribe: (listener: () => void) => () => void;
  /** Somebody wants to say something about these words. */
  write: (words: MarkedWords) => void;
  /** Somebody wants to read the thread on some words. */
  open: (thread: ThreadId, by: AskedBy) => void;
  /** The text is there, until the result is called. */
  attach: (text: CommentedText) => () => void;
}
