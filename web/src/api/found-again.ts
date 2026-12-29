import type { Lost } from "./errors";
import type { RequestInput, RouteKey } from "./request";
import type {
  ApiRoutes,
  Comment,
  CommentId,
  FileId,
  FileList,
  LinkPreview,
  LinkPreviewId,
  LinkPreviewList,
  PageId,
  PublicLinkId,
  StoredFile,
  ThreadId,
  ThreadWithComments,
  WorkspaceId,
} from "./types";

/**
 * What a change made or changed, found again on its page: for the answer to a change that the
 * server has made already (`done-before.ts`). Each of these reads how things are now.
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

/** The public links of a page, which are few enough to come at once. */
export async function linksOf(ask: Ask, { workspace_id, page_id }: OnPage) {
  const path = { workspace_id, page_id };
  const all = await ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/public-links", {
    path,
  });
  return all.links;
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

/** A thread of comments with the part of them that follows `after`, or nothing where no thread is named. */
export async function thread(
  ask: Ask,
  page: { workspace_id: WorkspaceId; page_id: PageId },
  thread_id: ThreadId | undefined,
  after: CommentId | null = null,
): Promise<ThreadWithComments | undefined> {
  if (thread_id === undefined) return undefined;
  const path = { ...page, thread_id };
  return ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}", {
    path,
    query: { after },
  });
}

/** One comment of a thread, as it reads now, in whichever part of the thread it is. */
export async function comment(
  ask: Ask,
  { thread_id, ...page }: { workspace_id: WorkspaceId; page_id: PageId; thread_id: ThreadId },
  comment_id: CommentId | undefined,
): Promise<Comment | undefined> {
  if (comment_id === undefined) return undefined;
  let after: CommentId | null = null;
  do {
    const part: ThreadWithComments | undefined = await thread(ask, page, thread_id, after);
    const found = part?.comments.find(({ id }) => id === comment_id);
    if (found !== undefined) return found;
    after = part?.next ?? null;
  } while (after !== null);
  return undefined;
}

/** A file on a page, in the list of all that are there: there is no other place that tells of it. */
export async function fileOnPage(
  ask: Ask,
  path: { workspace_id: WorkspaceId; page_id: PageId },
  file_id: FileId,
): Promise<StoredFile | undefined> {
  let after: FileId | null = null;
  do {
    const part: FileList = await ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/files", {
      path,
      query: { after },
    });
    const found = part.files.find(({ id }) => id === file_id);
    if (found !== undefined) return found;
    after = part.next;
  } while (after !== null);
  return undefined;
}

/** What a page shows of a link, in the list of all that it has. */
export async function linkPreview(
  ask: Ask,
  path: { workspace_id: WorkspaceId; page_id: PageId },
  href: string,
): Promise<LinkPreview | undefined> {
  let after: LinkPreviewId | null = null;
  do {
    const part: LinkPreviewList = await ask(
      "GET /api/workspaces/{workspace_id}/pages/{page_id}/link-previews",
      { path, query: { after } },
    );
    const found = part.previews.find((preview) => preview.href === href);
    if (found !== undefined) return found;
    after = part.next;
  } while (after !== null);
  return undefined;
}
