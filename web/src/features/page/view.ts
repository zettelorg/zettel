import { behaviourOf } from "@/api/errors";
import type { Page, PageId, PageNode, PageState } from "@/api/types";

/** What the server answered when it was asked for the page itself. A result of `useQuery` is one. */
export interface Asked {
  data: Page | undefined;
  error: Error | null;
}

export interface Known {
  /** The page the address names, or `null` when it names none. */
  id: PageId | null;
  /** The page in the tree, which lists what the reader can open and is not in the trash. */
  node: PageNode | undefined;
  asked: Asked;
  /** The workspace has said that the page was taken away from the reader, or deleted. */
  taken: boolean;
}

export type PageView =
  /** Nothing is known yet, or no longer: nothing of the page is drawn. */
  | { status: "loading" }
  /** There is no such page for the reader: deleted, never there, or not shared with them. */
  | { status: "missing" }
  /** The server could not be asked, and nothing is known to show instead. */
  | { status: "failed"; error: Error }
  | {
      status: "open";
      node: PageNode;
      state: PageState;
      /** Whether the page's own answer is there, and not only what the tree holds. */
      answered: boolean;
    };

const live: PageState = { state: "live" };

/**
 * What to draw of a page. Two sources say something about it: the tree, which is there first and
 * is kept current by the workspace's events, and the page's own answer, which alone knows a page
 * in the trash. A page that leaves the tree loses its kept answer in the same step, so "in neither"
 * means that nothing is known, and nothing of the page stays on the screen until the server has
 * said what became of it. When the workspace itself has said that the page is gone, there is
 * nothing to wait for.
 */
export function pageView({ id, node, asked, taken }: Known): PageView {
  if (id === null || taken) return { status: "missing" };
  const { data, error } = asked;
  // The server's last word, whatever was known before it.
  if (error !== null && behaviourOf(error) === "page") return { status: "missing" };
  if (data?.state.state === "trashed") {
    return { status: "open", node: data.node, state: data.state, answered: true };
  }
  const known = node ?? data?.node;
  if (known !== undefined) {
    return { status: "open", node: known, state: live, answered: data !== undefined };
  }
  return error === null ? { status: "loading" } : { status: "failed", error };
}
