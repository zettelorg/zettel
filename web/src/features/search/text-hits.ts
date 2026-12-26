import type { QueryClient } from "@tanstack/react-query";

import { ApiError } from "@/api/errors";
import { keys } from "@/api/keys";
import { limits } from "@/api/limits";
import { request } from "@/api/request";
import type {
  IndexState,
  ReadAs,
  SearchCursor,
  SearchFilter,
  SearchHit,
  SearchRequest,
  SearchSort,
  WorkspaceId,
} from "@/api/types";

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

function asRequest({ text, filters }: TextQuestion, after: SearchCursor | null): SearchRequest {
  return {
    text: Array.from(text).slice(0, limits.search_text_chars).join(""),
    // The last word may be the beginning of one: somebody is typing.
    typing: "in_progress",
    filters: filters.slice(0, limits.search_filters),
    sort: sortFor(text),
    after,
  };
}

/** What the server found for one question. */
export interface TextAnswer {
  /** The `questionKey` of the question this answers. */
  question: string;
  hits: readonly SearchHit[];
  readAs: readonly ReadAs[];
  index: IndexState;
  /** Where the next part begins, or `null` when this was all. */
  next: SearchCursor | null;
}

/**
 * Why there is no answer: the server could not be reached, or it answered that it cannot search
 * right now.
 */
export type TextFailure = "unreachable" | "refused";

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
}

const idle: TextState = { status: "idle", answer: null, failure: null, more: false };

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
    if (known?.data !== undefined && Date.now() - known.dataUpdatedAt < FRESH_MS) {
      this.#set({ status: "answered", answer: known.data, failure: null, more: false });
      return;
    }
    this.#set({ ...this.#state, status: "waiting", failure: null, more: false });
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
          hits: found.hits,
          readAs: found.read_as,
          index: found.index,
          next: found.next,
        };
      },
      staleTime: FRESH_MS,
      retry: false,
    });
  }

  async #send(question: TextQuestion, turn: number): Promise<void> {
    try {
      const answer = await this.#fetch(question, null);
      if (turn !== this.#turn) return;
      this.#set({ status: "answered", answer, failure: null, more: false });
    } catch (error) {
      // An answer that nobody waits for any more failed for nobody.
      if (turn !== this.#turn) return;
      const failure = error instanceof ApiError ? "refused" : "unreachable";
      this.#set({ status: "failed", answer: null, failure, more: false });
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
    this.#set({ ...this.#state, more: true });
    try {
      const part = await this.#fetch(question, answer.next);
      if (turn !== this.#turn) return;
      const had = new Set(answer.hits.map(({ page }) => page.id));
      const hits = [...answer.hits, ...part.hits.filter(({ page }) => !had.has(page.id))];
      this.#set({
        status: "answered",
        answer: { ...answer, hits, next: part.next, index: part.index },
        failure: null,
        more: false,
      });
    } catch {
      // What is listed stays, and the row that asks for more can be chosen again.
      if (turn === this.#turn) this.#set({ ...this.#state, more: false });
    }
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
