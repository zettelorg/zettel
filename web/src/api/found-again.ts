import type { Lost } from "./errors";
import { findInParts, itemsOf } from "./list";
import type { RequestInput, RouteKey } from "./request";
import type {
  ApiRoutes,
  Comment,
  CommentId,
  LinkPreview,
  LinkPreviewId,
  PageId,
  PublicLinkId,
  ThreadId,
  ThreadWithComments,
  WorkspaceId,
} from "./types";

/**
 * What a change made or changed, found again on its page: for the answer to a change that the
 * server has made already (`done-before.ts`). Each of these reads how things are now. Only that
 * module imports this one, so that both arrive as one file, when the server first says so: what an
 * upload looks for is in `upload.ts`.
 */

/** Asks the server, as `request` does. */
export type Ask = <Route extends RouteKey>(
  route: Route,
  input: RequestInput<Route>,
) => Promise<ApiRoutes[Route]["response"]>;

interface OnPage {
  workspace_id: WorkspaceId;
  page_id: PageId;
}

/**
 * The names of all tags that a page has. What it had before is lost with the answer, and no screen
 * says it.
 */
export async function tagsOf(ask: Ask, { workspace_id, page_id }: OnPage) {
  const path = { workspace_id, page_id };
  const tags = await itemsOf(
    ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/tags", { path }),
  );
  return { id: page_id, tags: tags.map(({ name }) => name) };
}

/** The public links of a page, which are few enough to come at once. */
export function linksOf(ask: Ask, { workspace_id, page_id }: OnPage) {
  const path = { workspace_id, page_id };
  return itemsOf(ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/public-links", { path }));
}

/**
 * A public link with its address, once more: the server keeps the address if it has a secret key,
 * and shows it again to whoever has full access to the page. If it keeps none, the address is
 * `lost`. `undefined` for a link that has ended since.
 */
export async function linkWithAddress(
  ask: Ask,
  { workspace_id, page_id }: OnPage,
  link_id: PublicLinkId | undefined,
  lost: Lost,
) {
  if (link_id === undefined) return lost;
  const path = { workspace_id, page_id };
  const link = (await linksOf(ask, path)).find(({ id }) => id === link_id);
  if (link === undefined) return undefined;
  if (link.address === "shown_once") return lost;
  const shown = await ask(
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/address/read",
    { path: { ...path, link_id } },
  );
  return shown.kind === "address" ? { link, address: shown.address } : lost;
}

/** A thread of comments with the first part of them, or nothing where no thread is named. */
export async function thread(
  ask: Ask,
  page: { workspace_id: WorkspaceId; page_id: PageId },
  thread_id: ThreadId | undefined,
): Promise<ThreadWithComments | undefined> {
  if (thread_id === undefined) return undefined;
  return partOfThread(ask, { ...page, thread_id }, null);
}

const partOfThread = (
  ask: Ask,
  path: { workspace_id: WorkspaceId; page_id: PageId; thread_id: ThreadId },
  after: CommentId | null,
) =>
  ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}", {
    path,
    query: { after },
  });

/** One comment of a thread, as it reads now, in whichever part of the thread it is. */
export async function comment(
  ask: Ask,
  thread: { workspace_id: WorkspaceId; page_id: PageId; thread_id: ThreadId },
  comment_id: CommentId | undefined,
): Promise<Comment | undefined> {
  if (comment_id === undefined) return undefined;
  return findInParts(
    (after: CommentId | null) => partOfThread(ask, thread, after),
    ({ id }) => id === comment_id,
  );
}

/** What a page shows of a link, in the list of all that it has. */
export const linkPreview = (
  ask: Ask,
  path: { workspace_id: WorkspaceId; page_id: PageId },
  href: string,
): Promise<LinkPreview | undefined> =>
  findInParts(
    (after: LinkPreviewId | null) =>
      ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/link-previews", {
        path,
        query: { after },
      }),
    (preview) => preview.href === href,
  );
