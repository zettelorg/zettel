import type { PageId, PageNode, Space } from "@/api/types";

import type { Tree } from "./model";
import type { PendingKind, PendingOp } from "./pending";

/**
 * What the store of the tree shows, and what it tells whoever keeps things next to it.
 */

/** The tree as the server last said it, in a form that can be saved and read back. */
export interface TreeSnapshot {
  pages: readonly PageNode[];
  complete: boolean;
}

export interface StoreHooks {
  /** These pages are gone for the reader: whatever else is kept about them must go too. */
  gone: (ids: readonly PageId[]) => void;
  /** What the server said has changed, and `snapshot()` gives it. */
  saved: () => void;
  /** The spaces as the server just said them, for whoever else keeps them. */
  spaces: (spaces: readonly Space[]) => void;
  /**
   * Pages the tree did not have are in it now: made, restored or shared. What is kept by page,
   * such as the favourites, may name them again.
   */
  appeared: (ids: readonly PageId[]) => void;
}

/** Calls `again` later, the later the more often it has failed in a row. */
export type Retry = (again: () => void, failures: number) => void;

/** The pages of the open workspace, as far as they are loaded. */
export type TreeState =
  | { status: "loading" }
  | {
      status: "ready";
      /** The pages the reader can open, with the changes the server has not answered yet. */
      tree: Tree;
      /** False when the workspace has more pages than the browser holds: some are missing. */
      complete: boolean;
    };

export const loading: TreeState = { status: "loading" };

/** Everything the screen shows of the tree. A new object whenever any of it changes. */
export interface TreeView {
  state: TreeState;
  /** Whether there are a tree and its spaces to show. Until then both are empty. */
  loaded: boolean;
  /**
   * The spaces the reader can open. They belong to the tree: a page at the top of a space is
   * listed under it, so the two are read together and change on screen in one step.
   */
  spaces: readonly Space[];
  /** False when the workspace has more pages than the browser holds. */
  complete: boolean;
  /** The last attempt to read the tree failed, and another one is on its way. */
  failed: boolean;
  /** The pages, with the changes the server has not answered yet. */
  tree: Tree;
  pending: ReadonlyMap<PageId, PendingKind>;
  ops: readonly PendingOp[];
}

/**
 * What to do with a page of an answer that the tree does not have: hold it back while a page is
 * being made, or show it, when it was asked for by the making itself or by a screen that is open.
 */
export type Unknown = "hold" | "show";
