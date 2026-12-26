/**
 * What the page and the worker that holds the titles say to each other. Both ends are built from
 * this file, so a message is trusted as it arrives. `Id` is the page's id: the worker keeps the ids
 * and hands them back, so the page never turns a number into one.
 */

/** A hit of a search: the page, and what to mark in its title as offsets of the string. */
export interface TitleHit<Id> {
  id: Id;
  /**
   * Which of the page's other names was found, by its place among them, or `null` when it was
   * the title. `marks` are in that name then.
   */
  name: number | null;
  /** A start and an end, then the next pair. */
  marks: readonly number[];
  /**
   * Whether a word is missing in the title, or was taken for another one. If the server has pages
   * with all that was typed, those are meant and not this.
   */
  guessed: boolean;
}

/** Titles, column by column: a list of strings is copied to the worker faster than a list of objects. */
export interface TitleColumns<Id> {
  ids: Id[];
  titles: string[];
  /** When each was last edited, as the server writes times. */
  edited: string[];
  /** The page each one is in, or `null` at the top of a space. */
  above: (Id | null)[];
  /** What else each is called. A page is found by these as by its title. */
  names: string[][];
}

/** A page the person opened: `RecentPage` as the server sends it. */
export interface VisitInput<Id> {
  page_id: Id;
  visited_at: string;
  score_milli: number;
}

export type ToWorker<Id> =
  /** All titles, in parts. A part with `first` forgets what was there; one without `more` ends it. */
  | ({ type: "replace"; first: boolean; more: boolean } & TitleColumns<Id>)
  | { type: "patch"; changed: TitleColumns<Id>; removed: Id[] }
  | { type: "personal"; recent: VisitInput<Id>[]; favourites: Id[] }
  /** `number` comes back with the answer, so that the page can tell which question it is to. */
  | { type: "query"; number: number; text: string };

export type FromWorker<Id> =
  | { type: "hits"; number: number; hits: TitleHit<Id>[] }
  /** Every title of a `replace` is in the index, and questions are answered again. */
  | { type: "loaded"; titles: number }
  /** The matcher could not be loaded, or broke. Nothing more comes. */
  | { type: "failed" };

/** The page's end of the line to a worker. A test puts the worker's code behind it directly. */
export interface IndexPort<Id> {
  post: (message: ToWorker<Id>) => void;
  /** `failed` is for a worker that cannot be started or ended by itself. */
  listen: (on: (message: FromWorker<Id>) => void, failed: () => void) => void;
  close: () => void;
}
