import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";

import { parseText } from "@/api/boundary";
import type {
  AccountSignIn,
  InviteToken,
  LinkState,
  PasswordState,
  ScimAccess,
  ScimSettings,
  SignInMethods,
  SsoOverview,
  SsoProvider,
  SsoSettings,
  UnlinkedAccount,
} from "@/api/types";
import { listOf } from "@/test/lists";
import { testId } from "@/test/ids";
import { freshQueryClient } from "@/test/render-app";
import { UiProvider } from "@/ui";

/** Where the mocked server sends a browser that starts a sign-in. */
export const authorize =
  "https://sso.example.org/application/o/authorize/?client_id=zettel&state=abc";

function readInviteToken(): InviteToken {
  const token = parseText("InviteToken", "ab".repeat(32));
  if (token === null) throw new Error("the invite token of the tests is malformed");
  return token;
}

export const inviteToken = readInviteToken();

export function aProvider(changes: Partial<SsoProvider> = {}): SsoProvider {
  return {
    key: "oidc",
    name: "authentik",
    sign_out_url: "https://sso.example.org/application/o/zettel/end-session/",
    ...changes,
  };
}

/** A server with authentik next to passwords, which is how most of them are set up. */
export function methods(changes: Partial<SignInMethods> = {}): SignInMethods {
  return {
    password: "everyone",
    new_accounts: "invited",
    providers: [aProvider()],
    redirect_to: null,
    ...changes,
  };
}

/** What the app puts around every screen: its query cache, emptied, and the toasts. */
function providers(client: QueryClient = freshQueryClient()) {
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>
      <UiProvider>{children}</UiProvider>
    </QueryClientProvider>
  );
}

/** Around a hook under test. */
export const hookWrapper = () => providers();

/**
 * Draws `node` as the page at `address`, whatever that is. The app's own router drops the
 * parameters its routes do not declare; this one keeps the address as it was written, which is
 * what the page gets once its route declares them.
 */
export function renderAt(
  address: string,
  node: ReactNode,
  /** What the page knows before it is drawn, as when the first code of a page has asked already. */
  known: (client: QueryClient) => void = () => undefined,
) {
  const queryClient = freshQueryClient();
  known(queryClient);
  const Around = providers(queryClient);
  const root = createRootRoute();
  const page = createRoute({ getParentRoute: () => root, path: "$", component: () => node });
  const router = createRouter({
    routeTree: root.addChildren([page]),
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  const view = render(
    <Around>
      <RouterProvider router={router} />
    </Around>,
  );
  return { ...view, router, queryClient };
}

/** Ana's ways in: a password, and authentik in whatever state `link` says. */
export function accountSignIn(link: LinkState, password: PasswordState = "set"): AccountSignIn {
  return { password, providers: [{ provider: "oidc", name: "authentik", link }] };
}

/** The provider as the server lists it for somebody who has not connected it. */
export const notLinked: LinkState = { state: "not_linked" };

/** One of the ways into an account as the security page lists it, by its name. */
export async function signInMethod(name: string) {
  const list = await screen.findByRole("region", { name: "Sign-in methods" });
  return within(list).getByRole("listitem", { name });
}

/** A connection as the server lists it. Nobody has signed in through it yet. */
export function linked(changes: Partial<Extract<LinkState, { state: "linked" }>> = {}): LinkState {
  return {
    state: "linked",
    email: "ana@example.org",
    last_used_at: null,
    disconnect: "allowed",
    gifts: [],
    is_server_admin: false,
    ...changes,
  };
}

/** authentik as the guide sets it up, answering. */
export function settings(changes: Partial<SsoSettings> = {}): SsoSettings {
  return {
    key: "oidc",
    name: "authentik",
    issuer: "https://sso.example.org/application/o/zettel/",
    client: "zettel",
    redirect_uri: "https://notes.example.org/api/auth/sso/oidc/callback",
    logout_uri: "https://notes.example.org/api/auth/sso/oidc/logout",
    new_accounts: "invited",
    admin_group: null,
    workspaces: [],
    groups: [],
    session_days: 7,
    check: { state: "working" },
    changes: { count: "at_sign_in" },
    ...changes,
  };
}

export function overview(changes: Partial<SsoOverview> = {}): SsoOverview {
  return { password: "everyone", providers: [settings()], unlinked: [], ...changes };
}

/** Somebody who has not connected the provider. */
export function unlinked(n: number, name: string): UnlinkedAccount {
  return {
    user_id: testId("UserId", n),
    display_name: name,
    email: `${name.toLowerCase()}@home.example`,
  };
}

/** What the page asks for besides the overview, on a server where nobody has set any of it. */
export const nothingElse = {
  "GET /api/admin/sso/rules": () => listOf([]),
  "GET /api/admin/sso/scim": () => scim(null),
};

export const scim = (access: ScimAccess | null): ScimSettings => ({
  address: "https://notes.example.org/api/scim/v2",
  access,
});
