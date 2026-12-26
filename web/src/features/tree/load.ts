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

const isGivenUp = (signal: AbortSignal) => signal.aborted;

export interface ReadOptions {
  /** The most pages to read. */
  limit?: number;
  /**
   * A part could not be read, for the `failures`-th time in a row. Resolves when it is time to ask
   * for the same part again, and rejects when there is no point in asking.
   */
  between?: (failures: number, error: unknown) => Promise<void>;
}

/**
 * The whole tree, part by part. Each part names the page the next one starts after, so they can
 * only be asked for one after another. A part that fails is asked for again, and the parts that
 * arrived before it are kept: on a slow line the tree would otherwise never be read to its end.
 * `complete` is false when there are more pages than the browser holds.
 */
export async function readTree(source: TreeSource, signal: AbortSignal, options: ReadOptions = {}) {
  const { limit = TREE_LIMIT, between } = options;
  const pages: PageNode[] = [];
  let after: PageId | null = null;
  let failures = 0;
  for (;;) {
    let part: TreePage;
    try {
      part = await source.part(after, signal);
    } catch (error) {
      if (isGivenUp(signal) || between === undefined) throw error;
      failures += 1;
      await between(failures, error);
      // The reading may have been given up while it waited.
      if (isGivenUp(signal)) throw error;
      continue;
    }
    failures = 0;
    for (const page of part.pages) pages.push(page);
    after = part.next;
    if (after === null || pages.length >= limit) return { pages, complete: after === null };
  }
}

function inGroups<Item>(items: readonly Item[], size: number): Item[][] {
  const groups: Item[][] = [];
  for (let at = 0; at < items.length; at += size) groups.push(items.slice(at, at + size));
  return groups;
}

/** How long an answer is waited for. A request that takes longer has failed, and is made again. */
export const PATIENCE = 20_000;

/**
 * Runs a request that gives up after `PATIENCE`, or when `stop` says so. An answer that never
 * comes would otherwise be waited for without end, with the tree as it was still on screen.
 */
export function patiently<Answer>(
  run: (signal: AbortSignal) => Promise<Answer>,
  stop?: AbortSignal,
): Promise<Answer> {
  const request = new AbortController();
  const giveUp = () => {
    request.abort();
  };
  stop?.addEventListener("abort", giveUp);
  return new Promise<Answer>((resolve, reject) => {
    const timer = setTimeout(() => {
      giveUp();
      reject(new Error("the server did not answer in time"));
    }, PATIENCE);
    const done = () => {
      clearTimeout(timer);
      stop?.removeEventListener("abort", giveUp);
    };
    run(request.signal).then(
      (answer) => {
        done();
        resolve(answer);
      },
      (error: unknown) => {
        done();
        reject(error instanceof Error ? error : new Error("the request failed"));
      },
    );
  });
}

/** The pages of `workspace`, from the server. */
export function treeSource(workspace: WorkspaceId): TreeSource {
  const path = { workspace_id: workspace };
  return {
    part: (after, stop) =>
      patiently(
        (signal) =>
          request("GET /api/workspaces/{workspace_id}/tree", { path, query: { after } }, signal),
        stop,
      ),
    // Groups do not depend on each other, so they are asked for at the same time.
    pages: async (ids) => {
      const answers = await Promise.all(
        inGroups(ids, IDS_PER_REQUEST).map((group) =>
          patiently((signal) =>
            request(
              "GET /api/workspaces/{workspace_id}/pages",
              { path, query: { ids: group } },
              signal,
            ),
          ),
        ),
      );
      return answers.flat();
    },
    spaces: () =>
      patiently((signal) => request("GET /api/workspaces/{workspace_id}/spaces", { path }, signal)),
  };
}
