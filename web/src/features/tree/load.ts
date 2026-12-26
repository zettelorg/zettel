import { request } from "@/api/request";
import type { PageId, PageNode, Space, TreePage, WorkspaceId } from "@/api/types";

/** Where the pages of a workspace come from. A test plays the server through this. */
export interface TreeSource {
  /** The part of the tree after the page `after`, or the first one. */
  part: (after: PageId | null, signal: AbortSignal) => Promise<TreePage>;
  /** Those of the pages `ids` that the reader can open now. */
  pages: (ids: readonly PageId[]) => Promise<readonly PageNode[]>;
  /** The spaces the reader can open now. */
  spaces: () => Promise<readonly Space[]>;
}

/** The most titles the browser holds. Beyond that the tree is cut off, and says so. */
export const TREE_LIMIT = 100_000;
/** The most ids the server takes in one question. */
const IDS_PER_REQUEST = 100;

/**
 * The whole tree, part by part. Each part names the page the next one starts after, so they can
 * only be asked for one after another. `complete` is false when there are more pages than the
 * browser holds.
 */
export async function readTree(source: TreeSource, signal: AbortSignal, limit = TREE_LIMIT) {
  const pages: PageNode[] = [];
  let after: PageId | null = null;
  do {
    const part: TreePage = await source.part(after, signal);
    for (const page of part.pages) pages.push(page);
    after = part.next;
  } while (after !== null && pages.length < limit);
  return { pages, complete: after === null };
}

function inGroups<Item>(items: readonly Item[], size: number): Item[][] {
  const groups: Item[][] = [];
  for (let at = 0; at < items.length; at += size) groups.push(items.slice(at, at + size));
  return groups;
}

/** The pages of `workspace`, from the server. */
export function treeSource(workspace: WorkspaceId): TreeSource {
  const path = { workspace_id: workspace };
  return {
    part: (after, signal) =>
      request("GET /api/workspaces/{workspace_id}/tree", { path, query: { after } }, signal),
    // Groups do not depend on each other, so they are asked for at the same time.
    pages: async (ids) => {
      const answers = await Promise.all(
        inGroups(ids, IDS_PER_REQUEST).map((group) =>
          request("GET /api/workspaces/{workspace_id}/pages", { path, query: { ids: group } }),
        ),
      );
      return answers.flat();
    },
    spaces: () => request("GET /api/workspaces/{workspace_id}/spaces", { path }),
  };
}
