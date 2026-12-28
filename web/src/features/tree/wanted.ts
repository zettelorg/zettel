import type { PageId, PageNode } from "@/api/types";

import type { Tree } from "./model";

/**
 * The pages that a screen shows now and that the tree has to hold for it. The server leaves the
 * rows of a database out of the tree, because there may be a hundred thousand, so the tree asks
 * for the one that is open by itself and keeps no other.
 */
export class Wanted {
  /** How many screens want each page. */
  readonly #pages = new Map<PageId, number>();

  /** One more screen wants it. Says whether that is the first one. */
  add(id: PageId): boolean {
    const before = this.#pages.get(id) ?? 0;
    this.#pages.set(id, before + 1);
    return before === 0;
  }

  /** One screen wants it no longer. Says whether that was the last one. */
  drop(id: PageId): boolean {
    const left = (this.#pages.get(id) ?? 1) - 1;
    if (left > 0) this.#pages.set(id, left);
    else this.#pages.delete(id);
    return left <= 0;
  }

  /**
   * The wanted pages that a reading of the whole tree did not bring, which is every row among
   * them. Those that `tree` has are put into `read`, so that they stay, and all are to be asked for.
   */
  keep(read: Map<PageId, PageNode>, tree: Tree): PageId[] {
    const rows = [...this.#pages.keys()].filter((id) => !read.has(id));
    for (const id of rows) {
      const known = tree.byId.get(id);
      if (known !== undefined) read.set(id, known);
    }
    return rows;
  }

  /**
   * Of the pages an answer brought, those that belong in `tree`: every page but a row that no
   * screen wants. An event names a row like any page, and the tree would fill with them.
   */
  sift(pages: readonly PageNode[], tree: Tree): readonly PageNode[] {
    const brought = new Map(pages.map((page) => [page.id, page]));
    const kindOf = (id: PageId) => (brought.get(id) ?? tree.byId.get(id))?.kind;
    return pages.filter((page) => this.#pages.has(page.id) || !isRow(page, kindOf));
  }
}

/** Whether a page is a row: a page below a database, which `kindOf` knows if it is in the tree. */
function isRow(page: PageNode, kindOf: (id: PageId) => PageNode["kind"] | undefined): boolean {
  return page.placement.at === "child" && kindOf(page.placement.parent_id) === "database";
}

/** Whether `id` is a row in `tree`. */
export function isRowIn(tree: Tree, id: PageId): boolean {
  const page = tree.byId.get(id);
  return page !== undefined && isRow(page, (parent) => tree.byId.get(parent)?.kind);
}
