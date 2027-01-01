import { vi } from "vitest";

import { parseText } from "@/api/boundary";
import type {
  Favorite,
  MeaningState,
  PageId,
  PageNode,
  RecentPage,
  SearchCursor,
  SearchHit,
} from "@/api/types";
import {
  nothingKnown,
  questionKey,
  type SimilarAnswer,
  type TextAnswer,
  type TextFailure,
  type TextQuestion,
  type TextState,
} from "@/features/search";
import { buildTree } from "@/features/tree";
import type { IndexState, TitleHit } from "@/lib/title-index";
import { testId, testTime } from "@/test/ids";
import { aNode, aSpace, testPosition } from "@/test/pages";

import { effects, foundBy, type Action, type ActionId } from "./actions";
import { SwitcherModel, type Clock, type Lists, type NearSource, type TextSource } from "./model";

/** What the tests of the switcher's model share: three pages, and a model with a clock to turn. */

const me = testId("UserId", 1);
export const budget = aNode(1, { title: "Budget" });
export const plan = aNode(2, { title: "Budget plan" });
export const pie = aNode(3, { title: "Apple pie" });
const all = [budget, plan, pie];

export const visit = (page: PageNode): RecentPage => ({
  page_id: page.id,
  visited_at: testTime("2026-12-25T09:00:00Z"),
  score_milli: 1000,
});
export const favourite = (page: PageNode): Favorite => ({
  page_id: page.id,
  position: testPosition("a0"),
});
/** One of the fixed actions as the app makes it, with a label of the test's and nothing to run. */
export const fixed = (id: ActionId, label: string, run: () => void = () => undefined): Action => ({
  id,
  label,
  words: foundBy(id, label),
  effect: effects[id],
  run,
});
const actions: Action[] = [fixed("new_page", "New page in Private"), fixed("theme", "Dark theme")];

export function lists(changes: Partial<Lists> = {}, pages: readonly PageNode[] = all): Lists {
  return {
    sources: { tree: buildTree(pages), spaces: [aSpace(1, { name: "Home" })], me },
    recent: [],
    favourites: [],
    actions,
    offers: [],
    onScreen: null,
    complete: true,
    known: nothingKnown,
    ...changes,
  };
}

/** The search in the text of pages, with a server whose answers the test gives. */
export function textSource() {
  let state: TextState = {
    status: "idle",
    answer: null,
    failure: null,
    more: false,
    moreFailed: false,
  };
  /** Every answer that was given since the last `forget`, as the real one keeps them. */
  const answers: TextAnswer[] = [];
  let asked: TextQuestion | null = null;
  const listeners = new Set<() => void>();
  const set = (change: Partial<TextState>) => {
    state = { ...state, ...change };
    for (const listener of listeners) listener();
  };
  const source = {
    // As the real one: asked at once, with the answer to the question before still there.
    ask: vi.fn((question: TextQuestion | null) => {
      asked = question;
      set(question === null ? { status: "idle", answer: null } : { status: "waiting" });
    }),
    composing: vi.fn<(now: boolean) => void>(),
    forget: vi.fn(() => {
      answers.length = 0;
    }),
    kept: () => new Set(answers.flatMap(({ hits }) => hits.map(({ id }) => id))),
    // As the real one: busy at once, until the test gives the part or lets it fail.
    more: vi.fn(() => {
      set({ more: true, moreFailed: false });
      return Promise.resolve();
    }),
    state: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  /** The server answers the question that was asked last. */
  const found = (hits: SearchHit[], changes: Partial<TextAnswer> = {}) => {
    if (asked === null) throw new Error("nothing was asked");
    const answer = {
      question: questionKey(asked),
      hits,
      readAs: [],
      query: { ignored: [], excluded: [], not_found: [] },
      index: { index: "ready" as const },
      meaning: "off" as const,
      next: null,
      ...changes,
    };
    answers.push(answer);
    set({ status: "answered", answer, failure: null, more: false });
  };
  const fail = (failure: TextFailure) => {
    set({ status: "failed", answer: null, failure });
  };
  /** The next part of the answer arrives, with `next` saying whether more follow. */
  const part = (hits: SearchHit[], next: SearchCursor | null = null) => {
    const before = state.answer;
    if (before === null) throw new Error("there is no answer to add to");
    set({ answer: { ...before, hits: [...before.hits, ...hits], next }, more: false });
  };
  /** The next part does not come. */
  const partFailed = () => {
    set({ more: false, moreFailed: true });
  };
  return { source, found, fail, part, partFailed, set, asked: () => asked };
}

/** The search for what means the same, with a server whose answers the test gives. */
export function nearSource() {
  let asked: TextQuestion | null = null;
  let answer: SimilarAnswer | null = null;
  let failed = false;
  const listeners = new Set<() => void>();
  const questions: string[] = [];
  const source: NearSource = {
    ask: (question) => {
      if (question !== null && asked !== null && questionKey(question) === questionKey(asked))
        return;
      asked = question;
      answer = null;
      failed = false;
      if (question !== null) questions.push(question.text);
    },
    answer: () => answer,
    waits: () => asked !== null && answer === null && !failed,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  /** The server answers the question that was asked last. */
  const found = (hits: SearchHit[], meaning: MeaningState = "ready") => {
    if (asked === null) throw new Error("nothing was asked");
    answer = { question: questionKey(asked), hits, meaning };
    for (const listener of listeners) listener();
  };
  /** Somebody may open less than before: the answer is gone at once, and is asked for anew. */
  const takenAway = () => {
    source.ask(null);
    for (const listener of listeners) listener();
  };
  const fail = () => {
    failed = true;
    for (const listener of listeners) listener();
  };
  return { source, found, takenAway, fail, questions };
}

/** A clock the test turns, and an index whose answers the test gives. */
export function setUp(
  first: Lists = lists(),
  texts: TextSource | null = null,
  near: NearSource | null = null,
) {
  let now = 1000;
  const timers = new Set<{ at: number; run: () => void }>();
  const clock: Clock = {
    now: () => now,
    after: (ms, run) => {
      const timer = { at: now + ms, run };
      timers.add(timer);
      return () => timers.delete(timer);
    },
  };
  const pass = (ms: number) => {
    now += ms;
    for (const timer of [...timers]) {
      if (timer.at > now) continue;
      timers.delete(timer);
      timer.run();
    }
  };
  let state: IndexState<PageId> = { status: "ready", answer: null, titles: 3 };
  const listeners = new Set<() => void>();
  const titles = {
    ask: vi.fn<(text: string) => void>(),
    state: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  const say = (change: Partial<IndexState<PageId>>) => {
    state = { ...state, ...change };
    for (const listener of listeners) listener();
  };
  const hitsOf = (pages: readonly PageNode[], guessed: boolean): TitleHit<PageId>[] =>
    pages.map(({ id }) => ({ id, name: null, marks: [0, 3], guessed }));
  const answer = (text: string, ...pages: PageNode[]) => {
    say({ answer: { text, hits: hitsOf(pages, false) } });
  };
  /** The index answers with titles that have all that was typed, and then ones that only resemble it. */
  const guess = (text: string, sure: readonly PageNode[], guessed: readonly PageNode[]) => {
    say({ answer: { text, hits: [...hitsOf(sure, false), ...hitsOf(guessed, true)] } });
  };
  const model = new SwitcherModel(titles, clock, texts, near);
  model.connect();
  model.setLists(first);
  const keys = () => model.view().rows.map((row) => `${row.group}:${row.key.slice(-2)}`);
  /** The rows as they are drawn: its group, then the end of its key, with `~` before a stale one. */
  const drawn = () =>
    model
      .view()
      .rows.map(
        (row) => `${row.kind === "text" && row.stale ? "~" : ""}${row.group}:${row.key.slice(-2)}`,
      );
  return { model, titles, say, answer, guess, pass, keys, drawn };
}

/** A place in the results, as the server gives one when more follow. */
export function moreFollow(): SearchCursor {
  const next = parseText("SearchCursor", "more");
  if (next === null) throw new Error("no cursor");
  return next;
}
