import type { PageId, PageNode } from "@/api/types";

import type { Tree } from "./model";

/** A page by its id, wherever it is known. */
type NodeOf = (id: PageId) => PageNode | undefined;

/**
 * The pages that a screen shows now and that the tree has to hold for it. The server leaves the
 * rows of a database out of the tree, because there may be a hundred thousand, so the tree asks
 * for the one that is open by itself and keeps no other. It does the same for a row above an open
 * page: a page below a row comes with the tree, and what says where it is has that row in it.
 */
export class Wanted {
  /** How many screens want each page. */
  readonly #pages = new Map<PageId, number>();
  /** What was asked for and has not come. Nothing is asked for twice, so a page that is gone ends it. */
  readonly #asked = new Set<PageId>();

  /** One more screen wants it. Gives what is to be asked for with that. */
  add(id: PageId, tree: Tree): PageId[] {
    this.#pages.set(id, (this.#pages.get(id) ?? 0) + 1);
    return this.missing(tree);
  }

  /**
   * One screen wants it no longer. Gives the rows that the tree held for that screen alone, which
   * leave the tree now.
   */
  drop(id: PageId, tree: Tree): PageId[] {
    const left = (this.#pages.get(id) ?? 1) - 1;
    if (left > 0) {
      this.#pages.set(id, left);
      return [];
    }
    const nodeOf: NodeOf = (page) => tree.byId.get(page);
    const mine = upFrom(id, nodeOf);
    this.#pages.delete(id);
    // Whoever wants it next asks for what did not come.
    this.#asked.clear();
    const held = this.#held(nodeOf);
    return mine.filter((page) => !held.has(page) && isRowIn(tree, page));
  }

  /** What `tree` lacks of the wanted pages and of the pages above them, and was not asked for yet. */
  missing(tree: Tree): PageId[] {
    const held = this.#held((id) => tree.byId.get(id));
    const lacking = [...held].filter((id) => !tree.byId.has(id) && !this.#asked.has(id));
    for (const id of lacking) this.#asked.add(id);
    return lacking;
  }

  /**
   * What a reading of the whole tree did not bring of the pages that are held, which is every row
   * among them. Those that `tree` has are put into `read`, so that they stay, and all are to be
   * asked for.
   */
  keep(read: Map<PageId, PageNode>, tree: Tree): PageId[] {
    const held = this.#held((id) => read.get(id) ?? tree.byId.get(id));
    const rows = [...held].filter((id) => !read.has(id));
    this.#asked.clear();
    for (const id of rows) {
      this.#asked.add(id);
      const known = tree.byId.get(id);
      if (known !== undefined) read.set(id, known);
    }
    return rows;
  }

  /**
   * Of the pages an answer brought, those that belong in `tree`: every page but a row that is not
   * held for a screen. An event names a row like any page, and the tree would fill with them.
   */
  sift(pages: readonly PageNode[], tree: Tree): readonly PageNode[] {
    const brought = new Map(pages.map((page) => [page.id, page]));
    const nodeOf: NodeOf = (id) => brought.get(id) ?? tree.byId.get(id);
    const held = this.#held(nodeOf);
    return pages.filter((page) => held.has(page.id) || !isRow(page, (id) => nodeOf(id)?.kind));
  }

  /** The wanted pages and every page above one of them, as far as `nodeOf` says what is above. */
  #held(nodeOf: NodeOf): Set<PageId> {
    return new Set([...this.#pages.keys()].flatMap((id) => upFrom(id, nodeOf)));
  }
}

/**
 * `id` and the pages above it, nearest first. It ends with the first one that `nodeOf` does not
 * know, which is what to ask for next, or at a page without a page above it.
 */
function upFrom(id: PageId, nodeOf: NodeOf): PageId[] {
  const path: PageId[] = [];
  let next: PageId | null = id;
  while (next !== null && !path.includes(next)) {
    path.push(next);
    const node: PageNode | undefined = nodeOf(next);
    next = node?.placement.at === "child" ? node.placement.parent_id : null;
  }
  return path;
}

/** Whether a page is a row: a page below a database, which `kindOf` knows if it is in the tree. */
function isRow(page: PageNode, kindOf: (id: PageId) => PageNode["kind"] | undefined): boolean {
  return page.placement.at === "child" && kindOf(page.placement.parent_id) === "database";
}

/** Whether `id` is a row in `tree`. */
function isRowIn(tree: Tree, id: PageId): boolean {
  const page = tree.byId.get(id);
  return page !== undefined && isRow(page, (parent) => tree.byId.get(parent)?.kind);
}
