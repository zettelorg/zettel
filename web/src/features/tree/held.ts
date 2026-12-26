import type { PageId, PageNode } from "@/api/types";

import type { PendingOp } from "./pending";

/**
 * Pages the tree did not have, heard of while a page was being made. One of them may be that very
 * page, told by the socket before the server answered: shown at once, it would stand next to its
 * own placeholder. They are held back, and shown when no page is being made any more.
 */
export class Held {
  readonly #pages = new Map<PageId, PageNode>();
  /** How many pages are being made, and have no answer yet. */
  #making = 0;

  /** A change begins. Only the making of a page matters here. */
  begin(op: PendingOp): void {
    if (op.op === "create") this.#making += 1;
  }

  /**
   * Of the pages an answer brought, those to show now. While a page is being made, the ones the
   * tree does not have (`has` says which it has) are kept here instead.
   */
  sift(pages: readonly PageNode[], has: (id: PageId) => boolean): readonly PageNode[] {
    if (this.#making === 0) return pages;
    for (const page of pages) if (!has(page.id)) this.#pages.set(page.id, page);
    return pages.filter(({ id }) => has(id));
  }

  /** These pages are gone: nothing is kept of them. */
  forget(ids: Iterable<PageId>): void {
    for (const id of ids) this.#pages.delete(id);
  }

  /**
   * The whole tree was read again, so it has every page that was held back, but for those in
   * `newer`: of them more was heard after the reading began, and they stay held.
   */
  keepOnly(newer: ReadonlySet<PageId>): void {
    for (const id of [...this.#pages.keys()]) if (!newer.has(id)) this.#pages.delete(id);
  }

  /** Nothing is kept: the connection is gone, and everything will be read anew. */
  clear(): void {
    this.#pages.clear();
  }

  /**
   * A change has its answer, or will never have one. The pages that were held back, once no page
   * is being made any more, without `ids`: those are the page just made, which its own answer brings.
   */
  release(op: PendingOp | null, ids: readonly PageId[]): PageNode[] {
    if (op?.op === "create") this.#making -= 1;
    if (this.#making > 0) return [];
    const pages = [...this.#pages.values()].filter(({ id }) => !ids.includes(id));
    this.#pages.clear();
    return pages;
  }
}
