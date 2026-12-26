import {
  createRootRoute,
  createRoute,
  lazyRouteComponent,
  notFound,
  redirect,
} from "@tanstack/react-router";

import type { SessionState } from "@/api/types";
import { safeNext } from "@/lib/local-path";

import { wasSignedOut } from "./erase";
import { landing } from "./landing";
import { queryClient } from "./query-client";
import { RootLayout } from "./root-layout";
import { sessionQuery } from "./session";
import { WorkspaceHome, WorkspaceLayout } from "./workspace";

// Each of these is a chunk of its own, loaded when one of its screens is first shown.
const auth = () => import("@/features/auth");
const account = () => import("@/features/account");
const settings = () => import("@/features/settings");
const admin = () => import("@/features/admin");
const sso = () => import("@/features/sso");

/** The person who is signed in, or a redirect to the page that comes first. */
function requireMe(session: SessionState, href: string) {
  switch (session.state) {
    case "setup_required":
      throw redirect({ to: "/setup" });
    case "anonymous": {
      const next = safeNext(href)?.href ?? "/";
      throw redirect({
        to: "/login",
        search: { ...(next !== "/" && { next }), ...(wasSignedOut() && { signed_out: true }) },
      });
    }
    case "authenticated":
      return session.me;
  }
}

const root = createRootRoute({
  // From the cache, or from the server once it was invalidated.
  beforeLoad: async () => ({ session: await queryClient.query(sessionQuery) }),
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
  // All that the login page reads from its address. `next` is where to go afterwards. With
  // `signed_out` the page waits for the person, and sends nobody to a provider by itself.
  validateSearch: (search): { next?: string; signed_out?: true } => {
    const next = safeNext(search["next"]);
    return {
      ...(next !== null && { next: next.href }),
      ...("signed_out" in search && { signed_out: true }),
    };
  },
  beforeLoad: ({ context, search }) => {
    const { state } = context.session;
    if (state === "setup_required") throw redirect({ to: "/setup" });
    if (state === "authenticated") throw redirect({ href: search.next ?? "/" });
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
  component: lazyRouteComponent(auth, "NoWorkspacePage"),
});

const workspace = createRoute({
  getParentRoute: () => signedIn,
  path: "/w/$slug",
  beforeLoad: ({ context, params }) => {
    if (!context.me.workspaces.some(({ slug }) => slug === params.slug)) throw notFound();
  },
  component: WorkspaceLayout,
});

const home = createRoute({
  getParentRoute: () => workspace,
  path: "/",
  component: WorkspaceHome,
});

const settingsLayout = createRoute({
  getParentRoute: () => workspace,
  path: "/settings",
  component: lazyRouteComponent(settings, "SettingsLayout"),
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

const profile = createRoute({
  getParentRoute: () => signedIn,
  path: "/account/profile",
  component: lazyRouteComponent(account, "ProfilePage"),
});

const security = createRoute({
  getParentRoute: () => signedIn,
  path: "/account/security",
  component: lazyRouteComponent(account, "SecurityPage"),
});

/** For the server's admins. To anyone else these pages do not exist. */
const instanceAdmin = createRoute({
  getParentRoute: () => signedIn,
  path: "/admin",
  beforeLoad: ({ context }) => {
    if (context.me.instance_role !== "admin") throw notFound();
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

export const routeTree = root.addChildren([
  start,
  setup,
  login,
  reset,
  invite,
  connect,
  signedIn.addChildren([
    noWorkspace,
    workspace.addChildren([
      home,
      settingsLayout.addChildren([general, members, groups, invites, tokens, audit]),
    ]),
    profile,
    security,
    instanceAdmin.addChildren([users, adminAudit, adminSso]),
  ]),
]);
