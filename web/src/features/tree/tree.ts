import { createContext, use, useEffect, useSyncExternalStore } from "react";

import type { PageId } from "@/api/types";

import type { Live } from "./live";
import { TreeStore, type TreeState, type TreeView } from "./store";

/** The tree of the workspace on screen. `PagesLayout` provides it to every screen below it. */
export const LiveTree = createContext<Live | null>(null);

/** What there is to show outside a workspace: a tree that never loads. */
const idle = new TreeStore(
  {
    part: () => new Promise(() => undefined),
    pages: () => Promise.resolve([]),
    spaces: () => new Promise(() => undefined),
  },
  {
    gone: () => undefined,
    saved: () => undefined,
    spaces: () => undefined,
    appeared: () => undefined,
  },
  () => undefined,
);

/** The tree with everything the sidebar shows of it. */
export function useTreeView(): TreeView {
  const { subscribe, view } = use(LiveTree)?.store ?? idle;
  return useSyncExternalStore(subscribe, view);
}

/**
 * The pages of the workspace in the address: `loading` until the server's tree is there, or one
 * that was saved in this browser. It is kept current from then on, and already shows the changes
 * the person made that the server has not answered yet.
 */
export function useTree(): TreeState {
  return useTreeView().state;
}

/**
 * Has the tree hold `page` and the pages above it. The screen of a page needs it: no reading of
 * the tree brings a row of a database, so the tree asks for the one that is shown. It stays there
 * when the caller is gone.
 */
export function useInTree(page: PageId): void {
  const store = use(LiveTree)?.store ?? idle;
  useEffect(() => store.want(page), [store, page]);
}

/** The tree's connection, for the parts that change it. */
export function useLive(): Live {
  const live = use(LiveTree);
  if (live === null)
    throw new Error("This needs the pages of a workspace: render it below PagesLayout.");
  return live;
}
