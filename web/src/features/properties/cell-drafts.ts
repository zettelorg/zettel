import type { PageId } from "@/api/types";

import type { Change } from "./change";
import type { Held } from "./held";
import { type DraftOfCell, draftOf, draftsByTab, forget, keep, type Kept } from "./kept";
import { tabName } from "./tab";

/**
 * What the cells of one screen hold, written down in this browser under a name for each cell and each tab. A field that is
 * open over a value which is not stored has a name of its own: what is typed there does not take the place of that
 * value before it is done.
 */
export class CellDrafts {
  readonly #scope: string;
  readonly #pageOf: (page: PageId) => PageId;

  /** `pageOf`: a row that is just being made is called something else on the screen than its page. */
  constructor(scope: string, pageOf: (page: PageId) => PageId) {
    this.#scope = scope;
    this.#pageOf = pageOf;
  }

  /** Those that other tabs have written, by their tab. */
  ofOthers(): ReadonlyMap<string, DraftOfCell[]> {
    return draftsByTab(this.#scope, tabName());
  }

  /** Whether something that the browser keeps under this name is of this screen. */
  isIn(name: string): boolean {
    return name.includes(`form-draft:value:${this.#scope}:`);
  }

  /** `key`: the cell, or one of the values beside what the cell has. */
  keep(key: string, { change: held, standing, typed, unheard }: Held<unknown>): void {
    const change = this.#kept(held);
    keep(this.#name(key), {
      change,
      typed: standing.is === "typed" ? typed : null,
      // The tab can go before the answer comes.
      unheard: standing.is === "sending" ? [...unheard, change.next] : unheard,
      wrong: standing.is === "wrong" ? standing.why : null,
    });
    const open = this.#nameOfOpen(key);
    if (typed === null || standing.is === "typed") forget(open);
    else keep(open, this.#keptTyped(held, typed));
  }

  forget(key: string): void {
    forget(this.#name(key));
    forget(this.#nameOfOpen(key));
  }

  #name = (key: string): DraftOfCell => draftOf(this.#scope, tabName(), key);
  #nameOfOpen = (key: string): DraftOfCell => `${this.#name(key)}:typed`;

  #kept = (change: Change): Change => ({ ...change, page: this.#pageOf(change.page) });

  #keptTyped(held: Change, typed: string): Kept {
    const change = this.#kept(held);
    return { change: { ...change, next: change.base }, typed, unheard: [], wrong: null };
  }
}
