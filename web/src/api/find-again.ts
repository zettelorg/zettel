import type { RequestInput, RouteKey } from "./request";
import type {
  ApiRoutes,
  AiConnectionId,
  AiConversationId,
  Comment,
  CommentId,
  FileId,
  FileList,
  GroupId,
  LinkPreview,
  LinkPreviewId,
  LinkPreviewList,
  PageId,
  SpaceId,
  StoredFile,
  TagId,
  ThreadId,
  ThreadWithComments,
  WorkspaceId,
} from "./types";

/**
 * Where a thing is once more that a change has made or changed: each of these asks the server for one
 * thing as it is now. `undefined` is for one that is gone, or that the change did not name.
 */

/** Asks the server, as `request` does. */
export type Ask = <Route extends RouteKey>(
  route: Route,
  input: RequestInput<Route>,
) => Promise<ApiRoutes[Route]["response"]>;

export async function workspace(ask: Ask, workspace_id: WorkspaceId | undefined) {
  if (workspace_id === undefined) return undefined;
  return ask("GET /api/workspaces/{workspace_id}", { path: { workspace_id } });
}

export async function connection(ask: Ask, connection_id: AiConnectionId | undefined) {
  const { connections } = await ask("GET /api/admin/assistant", {});
  return connections.find(({ id }) => id === connection_id);
}

/** A conversation with the assistant, in the list of the caller's own. */
export async function conversation(
  ask: Ask,
  workspace_id: WorkspaceId,
  conversation_id: AiConversationId | undefined,
) {
  const all = await ask("GET /api/workspaces/{workspace_id}/assistant/conversations", {
    path: { workspace_id },
  });
  return all.find(({ id }) => id === conversation_id);
}

export async function page(ask: Ask, workspace_id: WorkspaceId, page_id: PageId | undefined) {
  if (page_id === undefined) return undefined;
  const path = { workspace_id, page_id };
  return ask("GET /api/workspaces/{workspace_id}/pages/{page_id}", { path });
}

export async function space(ask: Ask, workspace_id: WorkspaceId, space_id: SpaceId | undefined) {
  const all = await ask("GET /api/workspaces/{workspace_id}/spaces", { path: { workspace_id } });
  return all.find(({ id }) => id === space_id);
}

export async function group(ask: Ask, workspace_id: WorkspaceId, group_id: GroupId | undefined) {
  const all = await ask("GET /api/workspaces/{workspace_id}/groups", { path: { workspace_id } });
  return all.find(({ id }) => id === group_id);
}

export async function tag(ask: Ask, workspace_id: WorkspaceId, tag_id: TagId | undefined) {
  const all = await ask("GET /api/workspaces/{workspace_id}/tags", {
    path: { workspace_id },
    query: { name: null },
  });
  return all.find(({ id }) => id === tag_id);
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
