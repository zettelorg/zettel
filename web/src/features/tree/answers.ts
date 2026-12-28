import { useCallback } from "react";

import type { PageNode } from "@/api/types";

import { useLive } from "./tree";

/** What becomes of a change to a page that another screen sent itself. */
export interface PageAnswer {
  /** The server made the change: this is the page as it is now. */
  landed: (node: PageNode) => void;
  /** The change failed, or no answer came: the tree learns nothing from it. */
  lost: () => void;
}

/**
 * For a screen that changes a page with a request of its own, as the page does with its title:
 * call the result in the moment the request is sent, and tell what came of it. The answer is the
 * server's newest word about the page, and the tree takes it at once, without waiting to hear of
 * the change on the workspace's connection, which may be down just then. It is believed only if
 * nothing newer was heard about the page meanwhile, like every answer the tree gets.
 *
 * The function is the same for as long as the workspace is, and may be called after the screen
 * that got it is gone.
 */
export function usePageAnswers(): () => PageAnswer {
  const { store } = useLive();
  return useCallback(() => {
    const ticket = store.ticket();
    return {
      landed: (node) => store.settle(null, ticket, [node], []),
      lost: () => store.fail(null, ticket),
    };
  }, [store]);
}

/**
 * For a screen that made a change of which the workspace's connection says nothing, and after
 * which pages are marked otherwise in the tree: a public link that was made, changed or ended
 * shows other pages than before, the page itself and those below it. Call the result once the
 * server has answered, and the tree is read again.
 */
export function useReachChanged(): () => void {
  const { store } = useLive();
  return useCallback(() => {
    store.changedMuch();
  }, [store]);
}
