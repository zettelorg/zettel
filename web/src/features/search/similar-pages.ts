import type { QueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { MeaningState, SearchHit, WorkspaceId } from "@/api/types";

import { asRequest, questionKey, type TextQuestion } from "./text-hits";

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
 */
export class SimilarPages {
  readonly #client: QueryClient;
  readonly #workspace: WorkspaceId;
  readonly #listeners = new Set<() => void>();
  #answer: SimilarAnswer | null = null;
  /** The question asked last, as its key. */
  #wanted: string | null = null;
  #flying: readonly unknown[] | null = null;

  constructor(client: QueryClient, workspace: WorkspaceId) {
    this.#client = client;
    this.#workspace = workspace;
  }

  answer = (): SimilarAnswer | null => this.#answer;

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
    if (this.#flying !== null) void this.#client.cancelQueries({ queryKey: this.#flying });
    this.#flying = null;
    if (question !== null) void this.#send(question, wanted);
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
        retry: false,
      });
      if (wanted !== this.#wanted) return;
      this.#answer = answer;
      for (const listener of this.#listeners) listener();
    } catch {
      // Whoever searches has what the words found. That there could be more is not worth a line.
    } finally {
      if (this.#flying === queryKey) this.#flying = null;
    }
  }
}
