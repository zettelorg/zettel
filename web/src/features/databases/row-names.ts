import type { PageId } from "@/api/types";

import { inParts } from "./desk-parts";
import type { Requests } from "./requests";

/**
 * What rows are called that no list on the screen has: those far down, and those that a filter leaves out. Whoever asks for
 * several at the same moment asks the server once.
 */
export class RowNames {
  readonly #search: Requests["search"];
  readonly #names = new Map<PageId, string>();
  #wanted = new Set<PageId>();
  #asked: Promise<void> | null = null;

  constructor(search: Requests["search"]) {
    this.#search = search;
  }

  /** For a row that is about to go. */
  note(page: PageId, title: string): void {
    this.#names.set(page, title);
  }

  of = (page: PageId): string | undefined => this.#names.get(page);

  /** Settles once the server has said it, or has not. */
  want(page: PageId): Promise<void> {
    if (this.#names.has(page)) return Promise.resolve();
    this.#wanted.add(page);
    this.#asked ??= Promise.resolve().then(() => this.#ask());
    return this.#asked;
  }

  async #ask(): Promise<void> {
    const parts = inParts([...this.#wanted]);
    this.#wanted = new Set();
    this.#asked = null;
    await Promise.all(
      parts.map(async (page_ids) => {
        const found = await this.#search({ page_ids, columns: [] }).catch(() => null);
        for (const { id, title } of found?.items ?? []) this.#names.set(id, title);
      }),
    );
  }
}
