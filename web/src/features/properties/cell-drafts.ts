import type { PageId } from "@/api/types";
import { randomUuid } from "@/lib/random-uuid";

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

  keep({ change: held, standing, typed, unheard }: Held<unknown>): void {
    const change = this.#kept(held);
    keep(this.#name(held), {
      change,
      typed: standing.is === "typed" ? typed : null,
      // The tab can go before the answer comes.
      unheard: standing.is === "sending" ? [...unheard, change.next] : unheard,
      wrong: standing.is === "wrong" ? standing.why : null,
    });
    const open = this.#nameOfOpen(held);
    if (typed === null || standing.is === "typed") forget(open);
    else keep(open, this.#keptTyped(held, typed));
  }

  /** What stood in a field that is gone, by itself. Gives its name. */
  keepLeft(change: Change, typed: string): DraftOfCell {
    const left: DraftOfCell = `${this.#nameOfOpen(change)}:${randomUuid()}`;
    keep(left, this.#keptTyped(change, typed));
    return left;
  }

  forget(change: Change): void {
    forget(this.#name(change));
    forget(this.#nameOfOpen(change));
  }

  #name = (change: Change): DraftOfCell => draftOf(this.#scope, tabName(), change);
  #nameOfOpen = (change: Change): DraftOfCell => `${this.#name(change)}:typed`;

  #kept = (change: Change): Change => ({ ...change, page: this.#pageOf(change.page) });

  #keptTyped(held: Change, typed: string): Kept {
    const change = this.#kept(held);
    return { change: { ...change, next: change.base }, typed, unheard: [], wrong: null };
  }
}
