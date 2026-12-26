import type { ApiError } from "./errors";
import type { RequestInput, RouteKey } from "./request";
import type { ApiRoutes, GroupId, Made, PageId, SpaceId, WorkspaceId } from "./types";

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

/** The answer of a route once more, or `undefined` when it cannot be had again. */
type Again<Route extends RouteKey> = (
  done: Done<Route>,
) => Promise<ApiRoutes[Route]["response"] | undefined>;

/** The answer was empty. */
const nothing = () => Promise.resolve(null);
/** The answer had a secret in it that the server cannot show again. */
const secret = () => Promise.resolve(undefined);
/** The server never says it here: nobody was signed in yet, or nothing is changed. */
const never = () => Promise.resolve(undefined);

const idOf = {
  workspace: (made: Made | null) => (made?.kind === "workspace" ? made.workspace_id : undefined),
  page: (made: Made | null) => (made?.kind === "page" ? made.page_id : undefined),
  space: (made: Made | null) => (made?.kind === "space" ? made.space_id : undefined),
  group: (made: Made | null) => (made?.kind === "group" ? made.group_id : undefined),
};

async function workspace(ask: Ask, workspace_id: WorkspaceId | undefined) {
  if (workspace_id === undefined) return undefined;
  return ask("GET /api/workspaces/{workspace_id}", { path: { workspace_id } });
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

/** The page that a request names in its address. */
const samePage = ({
  ask,
  input: { path },
}: {
  ask: Ask;
  input: { path: { workspace_id: WorkspaceId; page_id: PageId } };
}) => page(ask, path.workspace_id, path.page_id);

/** `tsc` fails here on a route without an entry, so a new change says where its answer is. */
const answers: { [Route in Change]: Again<Route> } = {
  "DELETE /api/auth/connect": never,
  "DELETE /api/me/sessions": nothing,
  "DELETE /api/me/sessions/{session_id}": nothing,
  "DELETE /api/me/sign-in/{provider}": nothing,
  "DELETE /api/workspaces/{workspace_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/groups/{group_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/members/{user_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/favorite": nothing,
  "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/spaces/{space_id}": nothing,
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
  "PATCH /api/workspaces/{workspace_id}/pages/{page_id}": samePage,
  "PATCH /api/workspaces/{workspace_id}/spaces/{space_id}": ({ ask, input: { path } }) =>
    space(ask, path.workspace_id, path.space_id),
  "POST /api/admin/users/{user_id}/reset-link": secret,
  "POST /api/auth/connect": nothing,
  "POST /api/auth/invites/accept": ({ ask, made }) => workspace(ask, idOf.workspace(made)),
  "POST /api/auth/invites/preview": never,
  "POST /api/auth/login": never,
  "POST /api/auth/logout": never,
  "POST /api/auth/password-reset": never,
  "POST /api/auth/sso/{provider}/start": never,
  "POST /api/setup": never,
  "POST /api/workspaces": ({ ask, made }) => workspace(ask, idOf.workspace(made)),
  "POST /api/workspaces/{workspace_id}/groups": ({ ask, input, made }) =>
    group(ask, input.path.workspace_id, idOf.group(made)),
  "POST /api/workspaces/{workspace_id}/invites": secret,
  "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link": secret,
  "POST /api/workspaces/{workspace_id}/orphans/{access_list_id}/takeover": nothing,
  "POST /api/workspaces/{workspace_id}/pages": ({ ask, input, made }) =>
    page(ask, input.path.workspace_id, idOf.page(made)),
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/inherit": nothing,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/restrict": nothing,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate": async (done) => {
    const copy = await page(done.ask, done.input.path.workspace_id, idOf.page(done.made));
    // How many pages were left out of the copy is not known any more, so nobody is told.
    return copy && { page: copy, skipped_restricted: 0 };
  },
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites": secret,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}/link": secret,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/move": samePage,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/restore": samePage,
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/trash": nothing,
  "POST /api/workspaces/{workspace_id}/spaces": ({ ask, input, made }) =>
    space(ask, input.path.workspace_id, idOf.space(made)),
  "POST /api/workspaces/{workspace_id}/tokens": secret,
  "PUT /api/me/password": nothing,
  "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}": nothing,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/access": nothing,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/favorite": nothing,
  "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit": never,
  "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access": nothing,
};

/** The same table for a route that may be any. */
const all: { [Route in RouteKey]?: Again<Route> } = answers;

/**
 * The answer to a change that was made before. Fails with `error`, which says so, when nobody can have
 * it again, and as an answer that never came when the server does not tell it now.
 */
export async function answerAgain<Route extends RouteKey>(
  ask: Ask,
  route: Route,
  input: RequestInput<Route>,
  error: ApiError,
): Promise<ApiRoutes[Route]["response"]> {
  const again = all[route];
  const answer = await again?.({ ask, input, made: error.body?.made ?? null });
  if (answer === undefined) throw error;
  return answer;
}
