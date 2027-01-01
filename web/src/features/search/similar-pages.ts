import { CancelledError, type QueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { MeaningState, SearchHit, WorkspaceEvent, WorkspaceId } from "@/api/types";

import { lostWith } from "./losses";
import { ASK_AFTER_MS, asRequest, questionKey, type TextQuestion } from "./text-hits";

/** The pages that say something like a question in other words. */
export interface SimilarAnswer {
  /** The `questionKey` of the question this answers. */
  question: string;
  hits: readonly SearchHit[];
  meaning: MeaningState;
}

/**
 * The pages that say what somebody looks for in other words, for a server that knows what pages
 * mean. It takes the server longer than words do, so it is asked once the typing has rested, and
 * by a request of its own: what the words find waits for nothing.
 *
 * Its answers are kept beside those of `TextHits`, by the same key: what takes a page out of those,
 * or forgets them all, does so here.
 *
 * **No page is shown that its reader may not open any more**, whether this browser knows the page
 * otherwise or not: a row of a database is in no tree. So whatever says that somebody can open
 * less takes the whole answer away (`heard`), also one that is on its way, and it is asked for
 * anew.
 */
export class SimilarPages {
  readonly #client: QueryClient;
  readonly #workspace: WorkspaceId;
  readonly #listeners = new Set<() => void>();
  #answer: SimilarAnswer | null = null;
  /** The question asked last, as its key. */
  #wanted: string | null = null;
  #flying: readonly unknown[] | null = null;
  /** The question is sent once this is over. */
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Whoever asks now does so because the answer was taken away. */
  #isAgain = false;

  constructor(client: QueryClient, workspace: WorkspaceId) {
    this.#client = client;
    this.#workspace = workspace;
  }

  answer = (): SimilarAnswer | null => this.#answer;

  /** Something is asked, and its answer is still to come. */
  waits = (): boolean => this.#timer !== undefined || this.#flying !== null;

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** Asks, unless that is what was asked last. `null` takes back what is on its way. */
  ask(question: TextQuestion | null): void {
    const wanted = question === null ? null : questionKey(question);
    if (wanted === this.#wanted) return;
    this.#wanted = wanted;
    this.#answer = null;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (this.#flying !== null) void this.#client.cancelQueries({ queryKey: this.#flying });
    this.#flying = null;
    if (question === null) return;
    if (!this.#isAgain) void this.#send(question, wanted);
    else {
      // Changes come in bursts.
      this.#timer = setTimeout(() => {
        this.#timer = undefined;
        void this.#send(question, wanted);
      }, ASK_AFTER_MS);
    }
  }

  /** Something has changed in the workspace. */
  heard(event: WorkspaceEvent): void {
    const lost = lostWith(event);
    if (lost === null) return;
    // What is on its way can have been found before the page was taken away.
    const has = lost === "any" || this.#answer?.hits.some(({ id }) => lost.has(id)) === true;
    if (this.waits() || has) this.#anew();
  }

  /** Forgets the answer. Whoever shows it asks again. */
  #anew(): void {
    if (this.#wanted === null) return;
    this.ask(null);
    this.#isAgain = true;
    this.#changed();
    this.#isAgain = false;
  }

  #changed(): void {
    for (const listener of this.#listeners) listener();
  }

  async #send(question: TextQuestion, wanted: string | null): Promise<void> {
    // The words are whole now: a beginning of one means nothing.
    const body = { ...asRequest(question, null), typing: "complete" as const };
    const queryKey = [...keys.search(this.#workspace), body];
    this.#flying = queryKey;
    try {
      const answer = await this.#client.query({
        queryKey,
        queryFn: async ({ signal }): Promise<SimilarAnswer> => {
          const path = { workspace_id: this.#workspace };
          const found = await request(
            "POST /api/workspaces/{workspace_id}/search",
            { path, body },
            signal,
          );
          const { similar: hits = [], meaning } = found;
          return { question: questionKey(question), hits, meaning };
        },
        staleTime: 0,
        // `TextHits.kept` finds these pages in the cache, until `TextHits.forget` takes them out.
        gcTime: Infinity,
        retry: false,
        // Nothing is said of a failure, also where an earlier answer is kept. Only the dialog that
        // asks to sign in opens.
        meta: { handles: "form" },
      });
      if (wanted !== this.#wanted) return;
      this.#answer = answer;
      this.#changed();
    } catch (error) {
      // Somebody has emptied the cache while it was on its way, and nobody has answered: it is asked for again.
      if (this.#flying !== queryKey) return;
      if (error instanceof CancelledError) this.#anew();
      else {
        // Whoever searches has what the words found. That there could be more is not worth a line.
        this.#flying = null;
        this.#changed();
      }
    } finally {
      if (this.#flying === queryKey) this.#flying = null;
    }
  }
}
