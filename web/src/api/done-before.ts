import { ApiError, DoneBefore, type Lost } from "./errors";
import type { RequestInput, RouteKey } from "./request";
import type {
  ApiRoutes,
  AiConnectionId,
  Comment,
  CommentId,
  FileId,
  FileList,
  GroupId,
  LinkPreview,
  LinkPreviewId,
  LinkPreviewList,
  LoginRequest,
  Made,
  PageId,
  SpaceId,
  StoredFile,
  TagId,
  ThreadId,
  ThreadWithComments,
  WorkspaceId,
} from "./types";

/**
 * What to answer for a change that the server has made already. A browser sends a request again by
 * itself when a connection breaks before the answer. The server does nothing the second time and
 * says `already_done`, so the change is there, and only its answer is lost. Whatever that said is
 * asked for here, and the screen that made the change never learns of it.
 */

/** Asks the server, as `request` does. */
export type Ask = <Route extends RouteKey>(
  route: Route,
  input: RequestInput<Route>,
) => Promise<ApiRoutes[Route]["response"]>;

type Change = Exclude<RouteKey, `GET ${string}`>;

interface Done<Route extends RouteKey> {
  ask: Ask;
  input: RequestInput<Route>;
  /** What the change made, if the server says so. */
  made: Made | null;
}

/**
 * The answer of a route once more, or what was in it when it cannot be had again. `undefined` is
 * for a thing that is gone. What is read again is how things are now, which can be newer than the
 * change: a screen that takes an answer for what it has just sent needs an entry that compares.
 */
type Again<Route extends RouteKey> = (
  done: Done<Route>,
) => Promise<ApiRoutes[Route]["response"] | ApiError | Lost | undefined>;

/** The answer was empty. */
const nothing = () => Promise.resolve(null);
/** The answer had the secret of something new in it. */
const secret = () => Promise.resolve("secret" as const);
/** The answer was a new link in the place of an older one. */
const link = () => Promise.resolve("link" as const);
/** The screen that asked says itself what to do now. */
const asked = () => Promise.resolve("news" as const);
/** The server never says it here: it takes no notice of the name, or nothing is changed. */
const never = () => Promise.resolve(undefined);

const idOf = {
  workspace: (made: Made | null) => (made?.kind === "workspace" ? made.workspace_id : undefined),
  page: (made: Made | null) =>
    made?.kind === "page" || made?.kind === "copy" ? made.page_id : undefined,
  space: (made: Made | null) => (made?.kind === "space" ? made.space_id : undefined),
  tag: (made: Made | null) => (made?.kind === "tag" ? made.tag_id : undefined),
  group: (made: Made | null) => (made?.kind === "group" ? made.group_id : undefined),
  connection: (made: Made | null) =>
    made?.kind === "ai_connection" ? made.connection_id : undefined,
  thread: (made: Made | null) => (made?.kind === "thread" ? made.thread_id : undefined),
  comment: (made: Made | null) => (made?.kind === "comment" ? made.comment_id : undefined),
};

async function workspace(ask: Ask, workspace_id: WorkspaceId | undefined) {
  if (workspace_id === undefined) return undefined;
  return ask("GET /api/workspaces/{workspace_id}", { path: { workspace_id } });
}

async function connection(ask: Ask, connection_id: AiConnectionId | undefined) {
  const { connections } = await ask("GET /api/admin/assistant", {});
  return connections.find(({ id }) => id === connection_id);
}

async function page(ask: Ask, workspace_id: WorkspaceId, page_id: PageId | undefined) {
  if (page_id === undefined) return undefined;
  const path = { workspace_id, page_id };
  return ask("GET /api/workspaces/{workspace_id}/pages/{page_id}", { path });
}

async function space(ask: Ask, workspace_id: WorkspaceId, space_id: SpaceId | undefined) {
  const all = await ask("GET /api/workspaces/{workspace_id}/spaces", { path: { workspace_id } });
  return all.find(({ id }) => id === space_id);
}

async function group(ask: Ask, workspace_id: WorkspaceId, group_id: GroupId | undefined) {
  const all = await ask("GET /api/workspaces/{workspace_id}/groups", { path: { workspace_id } });
  return all.find(({ id }) => id === group_id);
}

async function tag(ask: Ask, workspace_id: WorkspaceId, tag_id: TagId | undefined) {
  const all = await ask("GET /api/workspaces/{workspace_id}/tags", {
    path: { workspace_id },
    query: { name: null },
  });
  return all.find(({ id }) => id === tag_id);
}

/** A thread of comments with the part of them that follows `after`, or nothing where no thread is named. */
async function thread(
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
async function comment(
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
async function linkPreview(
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

/** The page that a request names in its address. */
const samePage = ({
  ask,
  input: { path },
}: {
  ask: Ask;
  input: { path: { workspace_id: WorkspaceId; page_id: PageId } };
}) => page(ask, path.workspace_id, path.page_id);

/** How the server writes a title that was sent. */
const asTitle = (text: string) => text.trim().normalize("NFC");

/**
 * The page after an edit. A title that was sent with the ones it may replace is an answer to be
 * relied on: whoever sent it takes it for the title of the page. If the page has another one by
 * now, somebody has renamed it since, and that is what the server says to a title that comes too
 * late.
 */
const editedPage: Again<"PATCH /api/workspaces/{workspace_id}/pages/{page_id}"> = async (done) => {
  const now = await samePage(done);
  const { body } = done.input;
  if (now === undefined || body.edit !== "set_title" || body.expected === undefined) return now;
  if (asTitle(now.node.title) === asTitle(body.title)) return now;
  const message = "the page has another title by now";
  return new ApiError(409, message, { code: "title_changed", message, field: null, made: null });
};

/**
 * The account that a link made, signed in with the password that was just chosen: the answer that
 * got lost had the session. Where that does not work, the screen says how to get in.
 */
async function signIn(ask: Ask, { email, password }: Pick<LoginRequest, "email" | "password">) {
  try {
    return await ask("POST /api/auth/login", { body: { email, password, kind: "browser" } });
  } catch {
    return undefined;
  }
}

/** `tsc` fails here on a route without an entry, so a new change says where its answer is. */
const answers: { [Route in Change]: Again<Route> } = {
  "DELETE /api/admin/assistant/connections/{connection_id}": nothing,
  "DELETE /api/auth/connect": never,
  "DELETE /api/me/sessions": nothing,
  "DELETE /api/me/sessions/{session_id}": nothing,
  "DELETE /api/me/sign-in/{provider}": nothing,
  "DELETE /api/admin/workspaces/{workspace_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/assistant/agreement": nothing,
  "DELETE /api/workspaces/{workspace_id}/groups/{group_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}": async ({
    ask,
    input: { path },
  }) => {
    const now = await group(ask, path.workspace_id, path.group_id);
    return now && { afterwards: now.filling.by === "provider" ? "may_come_back" : "stays_out" };
  },
  "DELETE /api/workspaces/{workspace_id}/imports/{import_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/imports/{import_id}/record": nothing,
  "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/members/{user_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/favorite": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/public-link": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/tags/{tag_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments/{comment_id}":
    nothing,
  "DELETE /api/workspaces/{workspace_id}/spaces/{space_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/tags/{tag_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/tokens/{token_id}": nothing,
  "PATCH /api/admin/users/{user_id}": async ({ ask, input }) => {
    const all = await ask("GET /api/admin/users", {});
    return all.find(({ id }) => id === input.path.user_id);
  },
  "PATCH /api/me": async ({ ask }) => {
    const session = await ask("GET /api/session", {});
    return session.state === "authenticated" ? session.me : undefined;
  },
  "PATCH /api/workspaces/{workspace_id}": ({ ask, input }) =>
    workspace(ask, input.path.workspace_id),
  "PATCH /api/workspaces/{workspace_id}/groups/{group_id}": ({ ask, input: { path } }) =>
    group(ask, path.workspace_id, path.group_id),
  "PATCH /api/workspaces/{workspace_id}/members/{user_id}": async ({ ask, input }) => {
    const { workspace_id, user_id } = input.path;
    const all = await ask("GET /api/workspaces/{workspace_id}/members", { path: { workspace_id } });
    return all.find((member) => member.user_id === user_id);
  },
  "PATCH /api/workspaces/{workspace_id}/pages/{page_id}": editedPage,
  "PATCH /api/workspaces/{workspace_id}/spaces/{space_id}": ({ ask, input: { path } }) =>
    space(ask, path.workspace_id, path.space_id),
  "PATCH /api/workspaces/{workspace_id}/tags/{tag_id}": ({ ask, input: { path } }) =>
    tag(ask, path.workspace_id, path.tag_id),
  "POST /api/admin/users/{user_id}/reset-link": link,
  "POST /api/auth/connect": nothing,
  "POST /api/auth/invites/accept": async ({ ask, input, made }) => {
    const { account } = input.body;
    if (account.kind === "current") return workspace(ask, idOf.workspace(made));
    // A new account is in the one workspace that it was made for.
    return (await signIn(ask, account.with))?.workspaces[0];
  },
  "POST /api/auth/invites/preview": never,
  "POST /api/auth/login": never,
  "POST /api/auth/logout": never,
  "POST /api/auth/password-reset": asked,
  "POST /api/auth/sso/{provider}/start": never,
  "POST /api/setup": ({ ask, input }) => signIn(ask, input.body),
  "POST /api/admin/assistant/connections": ({ ask, made }) =>
    connection(ask, idOf.connection(made)),
  "POST /api/admin/assistant/connections/{connection_id}/check": never,
  "POST /api/workspaces": ({ ask, made }) => workspace(ask, idOf.workspace(made)),
  "POST /api/workspaces/{workspace_id}/groups": ({ ask, input, made }) =>
    group(ask, input.path.workspace_id, idOf.group(made)),
  "POST /api/workspaces/{workspace_id}/imports/{import_id}/start": ({ ask, input: { path } }) =>
    ask("GET /api/workspaces/{workspace_id}/imports/{import_id}", { path }),
  "POST /api/workspaces/{workspace_id}/invites": secret,
  "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link": link,
  "POST /api/workspaces/{workspace_id}/orphans/{access_list_id}/takeover": nothing,
  "POST /api/workspaces/{workspace_id}/pages": ({ ask, input, made }) =>
    page(ask, input.path.workspace_id, idOf.page(made)),
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/inherit": nothing,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/restrict": nothing,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate": async (done) => {
    const copy = await page(done.ask, done.input.path.workspace_id, idOf.page(done.made));
    const skipped_restricted = done.made?.kind === "copy" ? done.made.skipped_restricted : 0;
    return copy && { page: copy, skipped_restricted };
  },
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/body/recover": never,
  // Which copy is of which file cannot be known any more, so they are made anew. The first ones take no
  // room and are seen nowhere, because no block names them.
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/copy": ({ ask, input }) =>
    ask("POST /api/workspaces/{workspace_id}/pages/{page_id}/files/copy", input),
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites": secret,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}/link": link,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/link-previews": ({
    ask,
    input: { path, body },
  }) => linkPreview(ask, path, body.href),
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/move": samePage,
  // Its page has one, and a new address takes the place of the one that got lost.
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-link": link,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-link/address": link,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/restore": samePage,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/threads": async ({ ask, input, made }) =>
    (await thread(ask, input.path, idOf.thread(made)))?.thread,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments": ({
    ask,
    input,
    made,
  }) => comment(ask, input.path, idOf.comment(made)),
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/trash": nothing,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/restore": asked,
  "POST /api/workspaces/{workspace_id}/search": never,
  "POST /api/workspaces/{workspace_id}/search/rebuild": ({ ask, input: { path } }) =>
    ask("GET /api/workspaces/{workspace_id}/search/state", { path }),
  "POST /api/workspaces/{workspace_id}/spaces": ({ ask, input, made }) =>
    space(ask, input.path.workspace_id, idOf.space(made)),
  "POST /api/workspaces/{workspace_id}/tags": ({ ask, input, made }) =>
    tag(ask, input.path.workspace_id, idOf.tag(made)),
  "POST /api/workspaces/{workspace_id}/tokens": secret,
  "PUT /api/me/password": asked,
  "PUT /api/admin/assistant/connections/{connection_id}": ({ ask, input }) =>
    connection(ask, input.path.connection_id),
  "PUT /api/workspaces/{workspace_id}/assistant/agreement": nothing,
  "PUT /api/workspaces/{workspace_id}/assistant/settings": nothing,
  "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}": nothing,
  "PUT /api/workspaces/{workspace_id}/notifications/read": ({ ask, input: { path } }) =>
    ask("GET /api/workspaces/{workspace_id}/notifications/count", { path }),
  "PUT /api/workspaces/{workspace_id}/notifications/{notification_id}/state": ({
    ask,
    input: { path },
  }) =>
    ask("GET /api/workspaces/{workspace_id}/notifications/count", {
      path: { workspace_id: path.workspace_id },
    }),
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/access": nothing,
  // The text of a page is written by its editor, over a socket. These are for programs.
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body": never,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/favorite": nothing,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown": never,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/public-link": async ({ ask, input }) => {
    const { path } = input;
    const now = await ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/public-link", {
      path,
    });
    return now.link ?? undefined;
  },
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/tags/{tag_id}": nothing,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments/{comment_id}": ({
    ask,
    input: { path },
  }) => comment(ask, path, path.comment_id),
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/state": async ({
    ask,
    input: { path },
  }) => (await thread(ask, path, path.thread_id))?.thread,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/name": nothing,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit": never,
  "PUT /api/workspaces/{workspace_id}/public-links": nothing,
  "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access": nothing,
  "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/assistant": ({ ask, input }) =>
    space(ask, input.path.workspace_id, input.path.space_id),
};

/** The same table for a route that may be any. */
const all: { [Route in RouteKey]?: Again<Route> } = answers;

/**
 * The answer to a change that was made before, or the error to fail with: `DoneBefore`, when it
 * cannot be had again. Fails by itself when the server does not tell it now.
 */
export async function answerAgain<Route extends RouteKey>(
  ask: Ask,
  route: Route,
  input: RequestInput<Route>,
  error: ApiError,
): Promise<ApiRoutes[Route]["response"] | ApiError> {
  const again = all[route];
  const answer = await again?.({ ask, input, made: error.body?.made ?? null });
  if (answer === undefined) return new DoneBefore(error, "news");
  return answer === "link" || answer === "secret" || answer === "news"
    ? new DoneBefore(error, answer)
    : answer;
}
