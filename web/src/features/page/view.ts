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
}

export type PageView =
  /** Nothing is known yet, or no longer: nothing of the page is drawn. */
  | { status: "loading" }
  /** There is no such page for the reader: deleted, never there, or not shared with them. */
  | { status: "missing" }
  /** The server could not be asked, and nothing is known to show instead. */
  | { status: "failed"; error: Error }
  | { status: "open"; node: PageNode; state: PageState };

const live: PageState = { state: "live" };

/**
 * What to draw of a page. Two sources say something about it: the tree, which is there first and
 * is kept current by the workspace's events, and the page's own answer, which alone knows a page
 * in the trash. A page that leaves the tree loses its kept answer in the same step, so "in neither"
 * means that nothing is known, and nothing of the page stays on the screen until the server has
 * said what became of it. The workspace's own word for it, `pages_removed`, does not say: it comes
 * for a page that went to the trash, which the reader can still open, as it does for one that was
 * deleted or taken away from them.
 *
 * Whether a public link shows the page is said by the node that is drawn, and by nothing beside
 * it: the row of the tree reads the same node, so the two never say different things. The
 * server names every page that a link begins to show, or stops showing, like any other page
 * that changed, and the tree reads those again.
 */
export function pageView({ id, node, asked }: Known): PageView {
  if (id === null) return { status: "missing" };
  const { data, error } = asked;
  // The server's last word, whatever was known before it.
  if (error !== null && behaviourOf(error) === "page") return { status: "missing" };
  if (data?.state.state === "trashed") {
    return { status: "open", node: data.node, state: data.state };
  }
  const known = node ?? data?.node;
  if (known !== undefined) {
    return { status: "open", node: known, state: live };
  }
  return error === null ? { status: "loading" } : { status: "failed", error };
}
