import type { Favorite, PageId, ReadAs, RecentPage } from "@/api/types";
import type { Sources } from "@/features/home";
import {
  nothingKnown,
  type Chip,
  type Known,
  type PickerKind,
  type SimilarAnswer,
  type TextQuestion,
  type TextState,
} from "@/features/search";
import type { IndexState } from "@/lib/title-index";

import type { Action, Offer } from "./actions";
import type { Row } from "./rows";

/** Where a chosen row is to open: in place of this screen, or in a tab of its own. */
export type Target = "here" | "new_tab";

/** The time, and a way to be called later. A test brings its own. */
export interface Clock {
  now: () => number;
  /** Calls `run` in `ms` milliseconds, unless the result is called first. */
  after: (ms: number, run: () => void) => () => void;
}

export const wallClock: Clock = {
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
  /** What the filters of a search can name. */
  known: Known;
}

/** Before the workspace has said anything. */
export const noLists: Lists = {
  sources: null,
  recent: [],
  favourites: [],
  actions: [],
  offers: [],
  onScreen: null,
  complete: true,
  known: nothingKnown,
};

/**
 * A line under the list:
 * - `nothing`: the typing has rested on a text that finds nothing;
 * - `reading`: the titles are not all there yet;
 * - `unavailable`: this browser cannot search titles;
 * - `incomplete`: the workspace has more pages than are searched;
 * - `empty`: nothing was typed, and there is nothing to offer yet.
 */
export type Note = "nothing" | "reading" | "unavailable" | "incomplete" | "empty";

/**
 * A line about the search in the text of pages, which the server does:
 * - `searching`: asked, and nothing of it to show yet;
 * - `building`: the server has not read every page yet that this person can open, so something may be
 *   missing. How many there are it does not say;
 * - `more_failed`: the next part of its answer did not come;
 * - `unreachable`: the server gave no answer;
 * - `refused`: it answered that it cannot search right now;
 * - `too_broad`: what was typed matches more than it looks through.
 */
export type TextNote =
  | { note: "searching" }
  | { note: "building" }
  | { note: "more_failed" }
  | { note: "unreachable" }
  | { note: "refused" }
  | { note: "too_broad" };

export interface SwitcherView {
  text: string;
  /** What is looked for, as a line that names it says it: the words, or the name of a filter. */
  words: string;
  /** The filters, in the order they were chosen. */
  chips: readonly Chip[];
  /** The filter that is being typed at the end of the text, which the rows offer choices for. */
  picking: PickerKind | null;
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
  textNote: TextNote | null;
  /** How the server read words that it did not find as they were typed. */
  readAs: readonly ReadAs[];
  /**
   * The sentences under the list: why nothing is listed, what is not searched, what was not
   * understood. A screen reader hears the same ones (`sentences.ts`).
   */
  lines: readonly string[];
  /** Nothing was found with the filters that are chosen: searching without them is offered. */
  canDropFilters: boolean;
  /** Where to put the caret in the box, when the text was changed by something but typing. */
  caret: number | null;
  /** For a screen reader, once the typing has rested. */
  announcement: string;
}

/** The index of titles as the switcher uses it. */
export interface TitleSource {
  ask: (text: string) => void;
  state: () => IndexState<PageId>;
  subscribe: (listener: () => void) => () => void;
}

/** The search for pages that mean the same as the switcher uses it. */
export interface NearSource {
  /** The same question again asks nothing. */
  ask: (question: TextQuestion | null) => void;
  answer: () => SimilarAnswer | null;
  /** Something is asked, and its answer is still to come. */
  waits: () => boolean;
  subscribe: (listener: () => void) => () => void;
}

/** The search in the text of pages as the switcher uses it. */
export interface TextSource {
  ask: (question: TextQuestion | null) => void;
  composing: (now: boolean) => void;
  /** The switcher was closed: what was found is not kept for the next time. */
  forget: () => void;
  /** The pages of every answer that is kept, on screen or not. */
  kept: () => ReadonlySet<PageId>;
  more: () => Promise<void>;
  state: () => TextState;
  subscribe: (listener: () => void) => () => void;
}
