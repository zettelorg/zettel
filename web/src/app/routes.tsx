import {
  createRootRoute,
  createRoute,
  lazyRouteComponent,
  notFound,
  redirect,
} from "@tanstack/react-router";

import { parseText } from "@/api/boundary";
import { invitePreviewQuery } from "@/api/invite-preview";
import { signInMethodsQuery } from "@/api/sign-in-methods";
import type { SessionState } from "@/api/types";
import { heldLinkFragment, linkPaths, takeLinkFragment } from "@/lib/link-fragment";
import { safeNext } from "@/lib/local-path";
import { signedOutHere } from "@/lib/signed-out";

import { diskOwner } from "./erase";
import { landing } from "./landing";
import { restoreCache } from "./persist";
import { queryClient } from "./query-client";
import { RootLayout } from "./root-layout";
import { sessionQuery } from "./session";
import { WorkspaceLayout } from "./workspace";

// Each of these is a chunk of its own, loaded when one of its screens is first shown.
const shell = () => import("./shell");
const auth = () => import("@/features/auth");
const account = () => import("@/features/account");
const settings = () => import("@/features/settings");
const admin = () => import("@/features/admin");
const sso = () => import("@/features/sso");
const tree = () => import("@/features/tree");
const finder = () => import("@/features/switcher");
const personal = () => import("@/features/home");
const page = () => import("@/features/page");
const trash = () => import("@/features/trash");
const spaces = () => import("@/features/spaces");
const orphans = () => import("@/features/orphans");

const entrance = ["/login", ...linkPaths];
const withoutSignIn = ["/setup", "/reset"];

/** For what is asked ahead of time: whoever needs the answer asks again, and shows a failure. */
const unseen = () => undefined;

/**
 * What the first screen needs is asked for next to the question of who is signed in, so that
 * nobody waits for one thing after another. Nothing here is waited for, and what fails is
 * reported by whoever needs it.
 *
 * - The code: the entrance for its own addresses and for a browser that belongs to nobody, which
 *   is about to be sent there; else the shell, and with it the tree of pages for an address in a
 *   workspace. The sign-in page loads neither.
 * - The ways to sign in, for a browser that belongs to nobody: whatever address it opens, the
 *   start page first of all, it nearly always ends at the sign-in page. Setting the server up and
 *   choosing a new password offer no sign-in.
 * - What an invite offers, as soon as its token is taken from the address. It is asked as whom
 *   the browser belongs to, which is who the session will most likely name.
 */
function askEarly(pathname: string): void {
  const owner = diskOwner();
  const code = owner === null || entrance.includes(pathname) ? auth : shell;
  void code().catch(unseen);
  if (code === shell && pathname.startsWith("/w/")) {
    void tree().catch(unseen);
    void finder().catch(unseen);
  }
  if (owner === null && !withoutSignIn.includes(pathname)) {
    void queryClient.query(signInMethodsQuery).catch(unseen);
  }
  if (pathname !== "/invite") return;
  const link = heldLinkFragment("/invite");
  const token = parseText("InviteToken", link?.text);
  if (link !== null && token !== null) {
    void queryClient.query(invitePreviewQuery(token, link.serial, owner)).catch(unseen);
  }
}

/**
 * Why the last attempt at a provider failed, as the server wrote it into the address. The word is
 * from outside: whoever shows it checks it, and never prints it. Present without a word it is
 * still a failure, and kept as one that nothing knows.
 */
function ssoSearch(search: Record<string, unknown>): { sso?: string } {
  if (!("sso" in search)) return {};
  return { sso: typeof search["sso"] === "string" ? search["sso"] : "unknown" };
}

/**
 * All that the login page reads from its address; anything else is dropped. `next` is where to go
 * afterwards. With `signed_out` the page waits for the person and sends nobody to a provider by
 * itself, and neither with `password`, the address to remember for a day without the provider, nor
 * with `sso`, after a failure. `with` names a provider to start at once.
 */
interface LoginSearch {
  next?: string;
  signed_out?: true;
  password?: true;
  with?: string;
  sso?: string;
}

function loginSearch(search: Record<string, unknown>): LoginSearch {
  const next = safeNext(search["next"]);
  const provider = search["with"];
  return {
    ...(next !== null && { next: next.href }),
    ...("signed_out" in search && { signed_out: true }),
    ...("password" in search && { password: true }),
    ...(typeof provider === "string" && { with: provider }),
    ...ssoSearch(search),
  };
}

/** The person who is signed in, or a redirect to the page that comes first. */
function requireMe(session: SessionState, href: string) {
  switch (session.state) {
    case "setup_required":
      throw redirect({ to: "/setup" });
    case "anonymous": {
      const next = safeNext(href)?.href ?? "/";
      throw redirect({
        to: "/login",
        search: { ...(next !== "/" && { next }), ...(signedOutHere() && { signed_out: true }) },
      });
    }
    case "authenticated":
      return session.me;
  }
}

const root = createRootRoute({
  beforeLoad: async ({ location }) => {
    // Before anything is asked or loaded, so that the secret of a link is gone from the address
    // even when the server does not answer.
    takeLinkFragment(location);
    askEarly(location.pathname);
    // Who is signed in may be on this browser's disk, with the pages they were looking at.
    await restoreCache();
    // From the cache, or from the server once it was invalidated.
    return { session: await queryClient.query(sessionQuery) };
  },
  component: RootLayout,
});

const start = createRoute({
  getParentRoute: () => root,
  path: "/",
  beforeLoad: ({ context, location }) => {
    throw redirect(landing(requireMe(context.session, location.href)));
  },
});

const setup = createRoute({
  getParentRoute: () => root,
  path: "/setup",
  component: lazyRouteComponent(auth, "SetupPage"),
});

const login = createRoute({
  getParentRoute: () => root,
  path: "/login",
  validateSearch: loginSearch,
  beforeLoad: ({ context, search }) => {
    const { state } = context.session;
    if (state === "setup_required") throw redirect({ to: "/setup" });
    if (state !== "authenticated") return;
    // Still signed in, so nobody sees the sign-in page that would say why signing in again failed.
    const { sso: failure } = search;
    if (failure !== undefined) {
      void sso()
        .then(({ announceFailure }) => announceFailure(failure, queryClient))
        .catch(() => undefined);
    }
    throw redirect({ href: search.next ?? "/" });
  },
  component: lazyRouteComponent(auth, "LoginPage"),
});

const reset = createRoute({
  getParentRoute: () => root,
  path: "/reset",
  component: lazyRouteComponent(auth, "ResetPage"),
});

const invite = createRoute({
  getParentRoute: () => root,
  path: "/invite",
  component: lazyRouteComponent(auth, "InvitePage"),
});

/** The question before an account is connected. Whoever comes with a password is not signed in yet. */
const connect = createRoute({
  getParentRoute: () => root,
  path: "/connect",
  component: lazyRouteComponent(sso, "ConnectPage"),
});

/** Everything below needs someone signed in, and gets them as `context.me`. */
const signedIn = createRoute({
  getParentRoute: () => root,
  id: "signed-in",
  beforeLoad: ({ context, location }) => ({ me: requireMe(context.session, location.href) }),
});

const noWorkspace = createRoute({
  getParentRoute: () => signedIn,
  path: "/no-workspace",
  beforeLoad: ({ context }) => {
    if (context.me.workspaces.length > 0) throw redirect(landing(context.me));
  },
  component: lazyRouteComponent(auth, "NoWorkspacePage"),
});

/** Everything below is drawn in the shell, "not found" and a failed screen included. */
const framed = createRoute({
  getParentRoute: () => signedIn,
  id: "shell",
  component: lazyRouteComponent(shell, "Shell"),
});

const workspace = createRoute({
  getParentRoute: () => framed,
  path: "/w/$slug",
  beforeLoad: ({ context, params }) => {
    if (!context.me.workspaces.some(({ slug }) => slug === params.slug)) throw notFound();
  },
  component: WorkspaceLayout,
});

/**
 * Around every screen of a workspace: its pages, kept current, and the tree of them in the
 * sidebar. It has no path of its own.
 */
const pages = createRoute({
  getParentRoute: () => workspace,
  id: "pages",
  component: lazyRouteComponent(tree, "PagesLayout"),
});

/** Below the pages: the quick switcher, on every screen of the workspace. */
const found = createRoute({
  getParentRoute: () => pages,
  id: "found",
  component: lazyRouteComponent(finder, "FinderLayout"),
});

const home = createRoute({
  getParentRoute: () => found,
  path: "/",
  component: lazyRouteComponent(personal, "HomePanel"),
});

const pageScreen = createRoute({
  getParentRoute: () => found,
  path: "/p/$pageRef",
  component: lazyRouteComponent(page, "PageScreen"),
});

const trashed = createRoute({
  getParentRoute: () => found,
  path: "/trash",
  component: lazyRouteComponent(trash, "TrashPage"),
});

const settingsLayout = createRoute({
  getParentRoute: () => found,
  path: "/settings",
  component: lazyRouteComponent(settings, "SettingsLayout"),
});

const settingsStart = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/",
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/w/$slug/settings/general", params, replace: true });
  },
});

const general = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/general",
  component: lazyRouteComponent(settings, "GeneralPage"),
});

const members = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/members",
  component: lazyRouteComponent(settings, "MembersPage"),
});

const groups = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/groups",
  component: lazyRouteComponent(settings, "GroupsPage"),
});

const invites = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/invites",
  component: lazyRouteComponent(settings, "InvitesPage"),
});

const tokens = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/tokens",
  component: lazyRouteComponent(settings, "TokensPage"),
});

const audit = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/audit",
  component: lazyRouteComponent(settings, "AuditPageView"),
});

const spaceSettings = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/spaces",
  component: lazyRouteComponent(spaces, "SpacesPage"),
});

const orphaned = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/orphans",
  component: lazyRouteComponent(orphans, "OrphansPage"),
});

const profile = createRoute({
  getParentRoute: () => framed,
  path: "/account/profile",
  component: lazyRouteComponent(account, "ProfilePage"),
});

const security = createRoute({
  getParentRoute: () => framed,
  path: "/account/security",
  // Connecting a provider leads back here, with the reason when it failed.
  validateSearch: ssoSearch,
  component: lazyRouteComponent(account, "SecurityPage"),
});

/** For the server's admins. To anyone else these pages do not exist. */
const instanceAdmin = createRoute({
  getParentRoute: () => framed,
  path: "/admin",
  beforeLoad: ({ context }) => {
    if (context.me.instance_role !== "admin") throw notFound();
  },
});

const adminStart = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/",
  beforeLoad: () => {
    throw redirect({ to: "/admin/users", replace: true });
  },
});

const users = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/users",
  component: lazyRouteComponent(admin, "UsersPage"),
});

const adminAudit = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/audit",
  component: lazyRouteComponent(admin, "AdminAuditPage"),
});

const adminSso = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/sso",
  component: lazyRouteComponent(sso, "SsoAdminPage"),
});

const settingsPages = [
  settingsStart,
  general,
  members,
  groups,
  invites,
  tokens,
  audit,
  spaceSettings,
  orphaned,
];

export const routeTree = root.addChildren([
  start,
  setup,
  login,
  reset,
  invite,
  connect,
  signedIn.addChildren([
    noWorkspace,
    framed.addChildren([
      workspace.addChildren([
        pages.addChildren([
          found.addChildren([home, pageScreen, trashed, settingsLayout.addChildren(settingsPages)]),
        ]),
      ]),
      profile,
      security,
      instanceAdmin.addChildren([adminStart, users, adminAudit, adminSso]),
    ]),
  ]),
]);
