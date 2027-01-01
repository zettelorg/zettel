import type { QueryClient } from "@tanstack/react-query";

import { ApiError } from "@/api/errors";
import { keys } from "@/api/keys";
import { limits } from "@/api/limits";
import { request } from "@/api/request";
import { sayFilters, type SearchFilter } from "@/api/search";
import type {
  IndexState,
  MeaningState,
  PageId,
  QueryRead,
  ReadAs,
  SearchCursor,
  SearchHit,
  SearchRequest,
  SearchSort,
  WorkspaceEvent,
  WorkspaceId,
} from "@/api/types";

import { lostWith } from "./losses";

/**
 * The pages whose text holds what somebody typed, asked of the server. It lives outside React,
 * next to the index of titles, and the switcher's model reads both.
 */

/** What to look for: the text as it was typed, and the filters. */
export interface TextQuestion {
  text: string;
  filters: readonly SearchFilter[];
}

/** How long after the last key the server is asked. */
export const ASK_AFTER_MS = 60;
/** How long an answer is as good as a new one, for whoever types the same again. */
const FRESH_MS = 30_000;

const LETTERS = /[\p{L}\p{N}]/gu;
/** Scripts in which one sign is a word, or most of one. */
const WORD_SIGN = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u;

/**
 * Whether a question is worth a request: from two letters on, or one sign of a script that writes
 * a word with one. Without any text, filters alone ask for a list by date.
 */
export function worthAsking({ text, filters }: TextQuestion): boolean {
  if (filters.length > 0) return true;
  return WORD_SIGN.test(text) || (text.match(LETTERS)?.length ?? 0) >= 2;
}

/** With words, what fits best comes first. A filter alone lists what was edited last. */
const sortFor = (text: string): SearchSort => (text.trim() === "" ? "edited_newest" : "best");

/** One text for a question, to tell whether an answer is the answer to it. */
export function questionKey({ text, filters }: TextQuestion): string {
  return JSON.stringify([text, filters]);
}

export function asRequest(
  { text, filters }: TextQuestion,
  after: SearchCursor | null,
): SearchRequest {
  return {
    text: Array.from(text).slice(0, limits.search_text_chars).join(""),
    // The last word may be the beginning of one: somebody is typing.
    typing: "in_progress",
    ...sayFilters(filters),
    sort: sortFor(text),
    ...(after !== null && { after }),
  };
}

/** What the server found for one question. */
export interface TextAnswer {
  /** The `questionKey` of the question this answers. */
  question: string;
  hits: readonly SearchHit[];
  readAs: readonly ReadAs[];
  /** What of the text was left out, or is on no page. */
  query: QueryRead;
  index: IndexState;
  /** Whether this server knows what pages mean: see `SimilarPages`. */
  meaning: MeaningState;
  /** Where the next part begins, or `null` when this was all. */
  next: SearchCursor | null;
}

/**
 * Why there is no answer: the server could not be reached, it answered that it cannot search
 * right now, or what was typed matches more than it looks through.
 */
export type TextFailure = "unreachable" | "refused" | "too_broad";

function failureOf(error: unknown): TextFailure {
  if (!(error instanceof ApiError)) return "unreachable";
  return error.code === "search_too_broad" ? "too_broad" : "refused";
}

export interface TextState {
  /**
   * - `idle`: nothing is asked, because there is too little to ask about.
   * - `waiting`: asked, and no answer yet. `answer` is still the one to the question before.
   * - `answered`: `answer` is the answer to the question asked last.
   * - `failed`: the question got no answer.
   */
  status: "idle" | "waiting" | "answered" | "failed";
  answer: TextAnswer | null;
  failure: TextFailure | null;
  /** The next part of the answer is on its way. */
  more: boolean;
  /** The next part was asked for and did not come. What is listed is still the answer. */
  moreFailed: boolean;
}

/**
 * `now` in the order of `before`, and what is new below that: of an answer that somebody looks at, only
 * what is gone may move a row.
 */
function inPlace(before: readonly SearchHit[], now: readonly SearchHit[]): SearchHit[] {
  const left = new Map(now.map((hit) => [hit.id, hit]));
  const stay = before.flatMap(({ id }) => {
    const hit = left.get(id);
    left.delete(id);
    return hit === undefined ? [] : [hit];
  });
  return [...stay, ...left.values()];
}

const idle: TextState = {
  status: "idle",
  answer: null,
  failure: null,
  more: false,
  moreFailed: false,
};

export class TextHits {
  readonly #client: QueryClient;
  readonly #workspace: WorkspaceId;
  readonly #listeners = new Set<() => void>();
  #state = idle;
  #wanted: TextQuestion | null = null;
  #composing = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Counts the questions, so that an answer knows whether it is still wanted. */
  #turn = 0;
  #flying: readonly unknown[] | null = null;
  /** The answer on screen is asked for once more: soon, now, or now and then again. */
  #check: "none" | "soon" | "now" | "again" = "none";

  constructor(client: QueryClient, workspace: WorkspaceId) {
    this.#client = client;
    this.#workspace = workspace;
  }

  state = (): TextState => this.#state;

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  #set(state: TextState): void {
    this.#state = state;
    for (const listener of this.#listeners) listener();
  }

  /**
   * Asks for `question`, a moment after the last call: whoever types on asks again, and only the
   * last question is sent. `null` asks nothing. Until the answer is there, the one before stays.
   */
  ask(question: TextQuestion | null): void {
    this.#wanted = question;
    this.#begin();
  }

  /**
   * An input method is putting a word together, or has finished one. What is in the box meanwhile
   * is no text yet: nothing is asked until the word is there.
   */
  composing(now: boolean): void {
    if (now === this.#composing) return;
    this.#composing = now;
    if (!now) this.#begin();
  }

  #key(question: TextQuestion, after: SearchCursor | null) {
    return [...keys.search(this.#workspace), asRequest(question, after)] as const;
  }

  #drop(): void {
    clearTimeout(this.#timer);
    this.#turn += 1;
    this.#check = "none";
    if (this.#flying !== null) void this.#client.cancelQueries({ queryKey: this.#flying });
    this.#flying = null;
  }

  #begin(): void {
    this.#drop();
    const question = this.#wanted;
    if (question === null || !worthAsking(question)) {
      if (this.#state !== idle) this.#set(idle);
      return;
    }
    if (this.#composing) return;
    const queryKey = this.#key(question, null);
    const known = this.#client.getQueryState<TextAnswer>(queryKey);
    // An answer from an index that was still being built is out of date as soon as it is given.
    const whole = known?.data?.index.index === "ready";
    if (known?.data !== undefined && whole && Date.now() - known.dataUpdatedAt < FRESH_MS) {
      this.#set({ ...idle, status: "answered", answer: known.data });
      return;
    }
    this.#set({ ...this.#state, status: "waiting", failure: null, more: false, moreFailed: false });
    const turn = this.#turn;
    this.#timer = setTimeout(() => void this.#send(question, turn), ASK_AFTER_MS);
  }

  #fetch(question: TextQuestion, after: SearchCursor | null): Promise<TextAnswer> {
    const queryKey = this.#key(question, after);
    this.#flying = queryKey;
    return this.#client.query({
      queryKey,
      queryFn: async ({ signal }): Promise<TextAnswer> => {
        const body = asRequest(question, after);
        const path = { workspace_id: this.#workspace };
        const found = await request(
          "POST /api/workspaces/{workspace_id}/search",
          { path, body },
          signal,
        );
        return {
          question: questionKey(question),
          hits: found.items,
          readAs: found.read_as,
          query: found.query,
          index: found.index,
          meaning: found.meaning,
          next: found.next,
        };
      },
      // Whether an answer that is there is good enough was decided before this was called.
      staleTime: 0,
      retry: false,
    });
  }

  async #send(question: TextQuestion, turn: number): Promise<void> {
    try {
      const answer = await this.#fetch(question, null);
      if (turn !== this.#turn) return;
      this.#set({ ...idle, status: "answered", answer });
    } catch (error) {
      // An answer that nobody waits for any more failed for nobody.
      if (turn !== this.#turn) return;
      this.#set({ ...idle, status: "failed", failure: failureOf(error) });
    } finally {
      if (turn === this.#turn) this.#flying = null;
    }
  }

  /**
   * Asks for the next part of the answer, and puts it below what is there. A page that the part
   * before had already is not listed twice.
   */
  async more(): Promise<void> {
    const { status, answer, more } = this.#state;
    const question = this.#wanted;
    if (status !== "answered" || answer?.next == null || more || question === null) return;
    const turn = this.#turn;
    this.#set({ ...this.#state, more: true, moreFailed: false });
    try {
      const part = await this.#fetch(question, answer.next);
      if (turn !== this.#turn) return;
      const had = new Set(answer.hits.map(({ id }) => id));
      const hits = [...answer.hits, ...part.hits.filter(({ id }) => !had.has(id))];
      const whole = { ...answer, hits, next: part.next, index: part.index };
      this.#set({ ...idle, status: "answered", answer: whole });
    } catch {
      // What is listed stays, and the row that asks for more can be chosen again.
      if (turn === this.#turn) this.#set({ ...this.#state, more: false, moreFailed: true });
    }
  }

  /**
   * Something has changed in the workspace. A page that is known to be gone is gone at once. If it can be
   * any page, the answer is asked for anew, and its rows hold their places until that is there. An
   * answer that is not on screen is forgotten: nobody types its question to see what was true before.
   */
  heard(event: WorkspaceEvent): void {
    const lost = lostWith(event);
    if (lost === null || this.#wanted === null) return;
    const { status, more } = this.#state;
    // It is asked for once more after this, so its answer may be shown.
    if (lost === "any" && this.#check !== "none") {
      if (this.#check === "now") this.#check = "again";
      return;
    }
    const isSettled = status === "answered" && !more && this.#check === "none";
    this.#drop();
    this.forget();
    if (lost !== "any") this.#without(lost);
    if (status === "waiting") this.#begin();
    // What was on its way can have been found before the page was taken away.
    else if (status === "answered" && (lost === "any" || !isSettled)) this.#checkSoon();
  }

  #without(lost: ReadonlySet<PageId>): void {
    const { answer } = this.#state;
    if (answer === null) return;
    const hits = answer.hits.filter(({ id }) => !lost.has(id));
    this.#set({ ...this.#state, answer: { ...answer, hits }, more: false });
  }

  #checkSoon(): void {
    this.#check = "soon";
    const turn = this.#turn;
    // Changes come in bursts.
    this.#timer = setTimeout(() => void this.#checkNow(turn), ASK_AFTER_MS);
  }

  /** Asks for as much as is listed. Without an answer nobody knows what may be shown, so nothing is. */
  async #checkNow(turn: number): Promise<void> {
    const [question, { answer }] = [this.#wanted, this.#state];
    if (turn !== this.#turn || question === null || answer === null) return;
    // A word is being put together, and these rows are of the text before it: nobody asks about those.
    if (answer.question !== questionKey(question)) {
      this.#set(idle);
      return;
    }
    this.#check = "now";
    try {
      let now = await this.#fetch(question, null);
      while (turn === this.#turn && now.next !== null && now.hits.length < answer.hits.length) {
        const part = await this.#fetch(question, now.next);
        now = { ...part, hits: [...now.hits, ...part.hits] };
      }
      if (turn !== this.#turn) return;
      const isOld = this.#isToCheckAgain();
      const hits = inPlace(this.#state.answer?.hits ?? [], now.hits);
      this.#drop();
      this.#set({ ...idle, status: "answered", answer: { ...now, hits } });
      if (!isOld) return;
      this.forget();
      this.#checkSoon();
    } catch (error) {
      if (turn !== this.#turn) return;
      this.#drop();
      this.#set({ ...idle, status: "failed", failure: failureOf(error) });
    }
  }

  // Read anew: it can be another one after every wait.
  #isToCheckAgain = () => this.#check === "again";

  /**
   * The pages of every answer that is kept, on screen or not: an answer is shown again to whoever
   * types its question again, and a page that was taken from the reader meanwhile must not be.
   */
  kept(): Set<PageId> {
    const pages = new Set<PageId>();
    const answers = this.#client.getQueriesData<TextAnswer>({
      queryKey: keys.search(this.#workspace),
    });
    for (const [, answer] of answers) {
      for (const { id } of answer?.hits ?? []) pages.add(id);
    }
    for (const { id } of this.#state.answer?.hits ?? []) pages.add(id);
    return pages;
  }

  /**
   * Forgets every answer it has. An answer is as good as a new one for a moment, for whoever
   * types the same again, and no longer: the next time somebody searches, pages have changed.
   */
  forget(): void {
    this.#client.removeQueries({ queryKey: keys.search(this.#workspace) });
  }

  /** Nothing is asked any more, and whatever is on its way is taken back. */
  close(): void {
    this.#wanted = null;
    this.#drop();
    this.forget();
    this.#state = idle;
  }
}
