import type { PageId } from "@/api/types";
import {
  questionKey,
  type OpenFilter,
  type TextAnswer,
  type TextQuestion,
  type TextState,
} from "@/features/search";
import type { Sources } from "@/features/home";
import type { IndexState, TitleHit } from "@/lib/title-index";

import { matchingActions, newNamed, type Action, type Typed } from "./actions";
import { foundByTitle, resting } from "./found";
import type { Guessing } from "./guesses";
import { switcherRows, type Groups, type Row } from "./rows";
import type { Lists, Note, TextNote } from "./view";

/**
 * What the list holds for what is typed, as pure functions of what is known. The model calls them
 * whenever something changes, and decides what of it is shown, selected and said.
 */

export const noGroups: Groups = { recent: [], favourites: [], pages: [], actions: [] };

/** How many pages found by their title are listed while the text of pages is searched too. */
export const TITLES_SHOWN = 5;
/** How many pages the index of titles finds at most: with so many listed, there may be more. */
export const TITLES_FOUND = 50;

/**
 * Whether a row may be selected without a key or the pointer, so that Enter alone runs it.
 *
 * A page may, however it was found, unless its row belongs to an earlier question: opening one
 * changes nothing. So may one of the choices for a filter. An action may only after a `>`, which
 * asks for actions; among titles, the words were meant for a page, and Enter must not run what
 * happens to share a word with one. And what creates or changes something, as a new page does,
 * only when words after the `>` have named it: never by being first in a list. Every action says
 * which of the two it is (`Action.effect`), so no new one comes past this.
 */
export function selectedByItself(row: Row, typed: Typed): boolean {
  switch (row.kind) {
    case "page":
      // A title that only resembles what was typed waits for the server, which may have better.
      return row.group !== "similar" || row.best;
    case "choice":
      return true;
    case "text":
      return !row.stale;
    case "more":
      return false;
    case "action":
      if (typed.only !== "actions") return false;
      return row.action.effect === "opens" || typed.any;
  }
}

/**
 * The row that is selected when none was: after a `>` the first row, if it may be. Among pages
 * the first one that may be, which is the first page: actions and offers stand above what the
 * server found, and Enter passes over them.
 */
export function firstByItself(rows: readonly Row[], typed: Typed): Row | null {
  const candidate =
    typed.only === "actions" ? rows[0] : rows.find((row) => selectedByItself(row, typed));
  return candidate !== undefined && selectedByItself(candidate, typed) ? candidate : null;
}

/**
 * Whether a row can be selected at all, by a key or the pointer. A row of an earlier question
 * cannot. The row that asks for more can while it is busy, so that the selection keeps its place
 * until the rows it asked for are there.
 */
export const canBeSelected = (row: Row): boolean => !(row.kind === "text" && row.stale);

/** Whether Enter or a click does something with a row that is selected. */
export const canBeChosen = (row: Row): boolean =>
  canBeSelected(row) && !(row.kind === "more" && row.busy);

/**
 * Where the selection is once the part that "More results" asked for is there, or did not come.
 * From that row it goes to the first page of the part. Without one it stays on the row, to ask
 * again, and where there is no such row any more it is nowhere. Anywhere else, it stays.
 */
export function selectedAfterMore(
  rows: readonly Row[],
  had: number,
  selected: Row["key"] | null,
): Row["key"] | null {
  if (selected !== "more:text") return selected;
  const first = rows.filter((row) => row.kind === "text")[had];
  return first?.key ?? (rows.some((row) => row.key === "more:text") ? "more:text" : null);
}

/**
 * Where an arrow key puts the selection among the rows that can be chosen, or `null` when there
 * are none: one step goes around the ends, a longer one stops at them.
 */
export function movedBy(
  rows: readonly Row[],
  selected: Row["key"] | null,
  by: number,
): Row["key"] | null {
  if (rows.length === 0) return null;
  const at = rows.findIndex(({ key }) => key === selected);
  // From no row at all, down is the first one and up the last.
  const from = at === -1 && by < 0 ? rows.length : at;
  const to = Math.abs(by) === 1 ? (from + by + rows.length) % rows.length : from + by;
  return rows[Math.min(Math.max(to, 0), rows.length - 1)]?.key ?? null;
}

export interface LocalInput {
  typed: Typed;
  lists: Lists;
  titles: IndexState<PageId>;
  /** A filter is being typed: the rows are the choices for it. */
  open: OpenFilter | null;
  /** A list that what was typed names is not there yet: nothing can be answered. */
  waits: boolean;
  /** Filters are chosen: the server lists everything, and this browser nothing. */
  filtered: boolean;
  /**
   * The server is asked about the text of pages as well: the pages found by title are cut down to
   * the first few, and what it finds counts.
   */
  asked: boolean;
  /** Whether the server lists a page, now or when more is asked for. */
  isListed: (page: PageId) => boolean;
  /** The person asked for all pages found by title. */
  all: boolean;
  /** What becomes of the titles that only resemble what was typed. */
  guesses: Guessing;
}

export interface LocalAnswer {
  rows: readonly Row[];
  /** Whether anything was found. An offer to make a page is no find. */
  found: boolean;
}

function choices({ lists }: LocalInput, open: OpenFilter): LocalAnswer {
  const rows = lists.known.choices(open).map(({ chip, label, hint }): Row => ({
    kind: "choice",
    group: `pick_${open.kind}`,
    key: `choice:${chip.key}`,
    chip,
    label,
    hint,
  }));
  return { rows, found: rows.length > 0 };
}

/** The pages found by title, cut down to the first few with a row that asks for the rest. */
function titleRows(
  rows: Row[],
  { capped, isListed }: { capped: boolean } & Pick<LocalInput, "isListed">,
) {
  const isFound = (row: Row) => row.kind === "page" && row.group === "pages";
  const pages = rows.filter(isFound);
  if (!capped || pages.length <= TITLES_SHOWN) return rows;
  const more: Row = {
    kind: "more",
    group: "pages",
    key: "more:pages",
    // The index stops looking at so many: there may be more, and nobody knows how many.
    label:
      pages.length < TITLES_FOUND
        ? `All ${pages.length} pages with this in their title`
        : "More pages with this in their title",
    busy: false,
  };
  const kept = new Set(pages.slice(0, TITLES_SHOWN));
  const shown = rows.filter((row) => !isFound(row) || kept.has(row));
  // Who looks further finds them in the list of the server.
  if (pages.slice(TITLES_SHOWN).every((row) => row.kind === "page" && isListed(row.key)))
    return shown;
  return [...shown.slice(0, TITLES_SHOWN), more, ...shown.slice(TITLES_SHOWN)];
}

/**
 * The pages found by title, with the actions below them. A title that has all that was typed is
 * a page that was found. One that only resembles it is listed below those, and only if the server
 * finds nothing or takes long: see `Guesses`.
 */
function titlesFound(
  { asked, all, guesses, isListed }: LocalInput,
  sources: Sources,
  hits: readonly TitleHit<PageId>[],
  actions: readonly Action[],
): LocalAnswer {
  const capped = asked && !all;
  const pages = foundByTitle(
    sources,
    hits.filter(({ guessed }) => !guessed),
  );
  const has = guesses === "shown" || guesses === "best";
  const guessed = has ? hits.filter((hit) => hit.guessed) : [];
  const similar = {
    pages: foundByTitle(sources, guessed).slice(0, capped ? TITLES_SHOWN : undefined),
    best: guesses === "best",
  };
  return {
    rows: titleRows(switcherRows({ ...noGroups, pages, actions, similar }), { capped, isListed }),
    found: pages.length + similar.pages.length > 0,
  };
}

/** What is listed before anything is typed. */
function atRest({ sources, recent, favourites, onScreen }: Lists): readonly Row[] {
  if (sources === null) return [];
  return switcherRows({ ...noGroups, ...resting(sources, recent, favourites, onScreen) });
}

/** What is listed after a `>`. */
function onlyActions(typed: Typed, actions: readonly Action[]): LocalAnswer {
  const matching = matchingActions(typed, actions);
  return { rows: switcherRows({ ...noGroups, actions: matching }), found: matching.length > 0 };
}

/**
 * What this browser finds by itself for the text as it is, or `null` while its index of titles
 * has not answered.
 */
export function localAnswer(input: LocalInput): LocalAnswer | null {
  const { typed, lists, titles, open, filtered, asked } = input;
  const { sources, actions, offers } = lists;
  if (input.waits) return null;
  if (typed.only === "actions") return onlyActions(typed, actions);
  if (open !== null) return choices(input, open);
  if (filtered) return { rows: [], found: false };
  if (!typed.any) return { rows: atRest(lists), found: true };
  const matching = input.guesses === "held" ? [] : matchingActions(typed, actions);
  const withNew = input.guesses === "held" ? [] : [...matching, ...newNamed(typed, offers)];
  // Without titles the actions are all there is to show, and the note says why.
  if (titles.status === "unavailable") {
    const rows = switcherRows({ ...noGroups, actions: withNew });
    return { rows, found: matching.length > 0 || !asked };
  }
  // An answer from titles that are not all read yet is no answer: a page may be missing in it.
  const { status, answer } = titles;
  if (status === "loading" || sources === null || answer?.text !== typed.words) return null;
  const withTitles = titlesFound(input, sources, answer.hits, withNew);
  return { ...withTitles, found: withTitles.found || matching.length > 0 };
}

export interface TextInput {
  /** What the server is asked, or `null` when it is asked nothing. */
  question: TextQuestion | null;
  /** `undefined` where there is no server to ask. */
  state: TextState | undefined;
  /** The pages that are listed above already. */
  listed: ReadonlySet<string>;
  /** The pages that left the workspace's tree while the list was open. */
  gone: ReadonlySet<PageId>;
  /** Everything else was on screen before the server answered. */
  late: boolean;
}

export interface TextRows {
  rows: readonly Row[];
  /** How many of them are the answer to the question as it is. */
  fresh: number;
  /** The answer to the question as it is has not come yet. */
  waiting: boolean;
}

/**
 * The rows of the pages found by title, each with what the server says of it: the line of its text
 * that has what was typed. Only once the rows may grow, see `Hand`.
 */
export function withText(rows: readonly Row[], answer: TextAnswer | null): readonly Row[] {
  if (answer === null) return rows;
  const hits = new Map(answer.hits.map((hit) => [hit.id, hit]));
  return rows.map((row) => {
    const hit = row.kind === "page" ? hits.get(row.key) : undefined;
    return hit === undefined || row.kind !== "page" ? row : { ...row, hit };
  });
}

/**
 * The rows for what the server found in the text of pages. A page that is listed above is not
 * repeated. Until the answer to the question is there, the rows of the one before stay, marked as
 * stale: they hold their place, and cannot be chosen.
 */
export function textRows({ question, state, listed, gone, late }: TextInput): TextRows {
  if (state === undefined) return { rows: [], fresh: 0, waiting: false };
  const { answer, status } = state;
  if (question === null || answer === null) {
    return { rows: [], fresh: 0, waiting: question !== null && status === "waiting" };
  }
  const stale = answerTo(question, state) === null;
  const group = question.filters.length > 0 ? "results" : late ? "late" : "pages";
  const rows: Row[] = answer.hits
    .filter(({ id }) => !listed.has(id) && !gone.has(id))
    .map((hit) => ({ kind: "text", group, key: hit.id, hit, stale }));
  if (!stale && answer.next !== null) {
    const label = state.more ? "Looking for more…" : "More results";
    rows.push({ kind: "more", group, key: "more:text", label, busy: state.more });
  }
  return { rows, fresh: stale ? 0 : rows.length, waiting: status === "waiting" };
}

/** The server's answer to the question as it is, or `null` while there is none. */
export function answerTo(question: TextQuestion | null, state: TextState): TextAnswer | null {
  const { answer, status } = state;
  if (question === null || answer === null || status !== "answered") return null;
  return answer.question === questionKey(question) ? answer : null;
}

/** The line about the search in the text of pages, if there is something to say. */
export function textNote(
  question: TextQuestion | null,
  state: TextState,
  shown: number,
): TextNote | null {
  if (question === null) return null;
  if (state.status === "failed" && state.failure !== null) return { note: state.failure };
  // While rows of the question before hold the place, nothing needs saying.
  if (state.status === "waiting") return shown === 0 ? { note: "searching" } : null;
  // Before that the index is being built: somebody has just asked for more, and waits for it.
  if (state.moreFailed) return { note: "more_failed" };
  return state.answer?.index.index === "building" ? { note: "building" } : null;
}

export interface NoteInput {
  typed: Typed;
  lists: Lists;
  titles: IndexState<PageId>;
  rows: readonly Row[];
  /** Nothing was found, and the typing has rested. */
  nothing: boolean;
  /** The rows are choices for a filter, or what the server lists for filters. */
  elsewhere: boolean;
  /** The server has answered for all titles of the workspace, however many this browser holds. */
  covered: boolean;
}

/** The line about what this browser searches by itself. */
export function localNote(input: NoteInput): Note | null {
  const { typed, lists, titles, rows, nothing, elsewhere, covered } = input;
  const { sources, complete } = lists;
  if (nothing) return "nothing";
  if (typed.only === "actions" || elsewhere) return null;
  if (!typed.any) {
    if (sources === null) return "reading";
    return rows.length === 0 ? "empty" : null;
  }
  if (titles.status === "unavailable") return "unavailable";
  if (titles.status === "loading" || sources === null) return "reading";
  return complete || covered ? null : "incomplete";
}
