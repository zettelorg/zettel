import {
  createRootRoute,
  createRoute,
  lazyRouteComponent,
  notFound,
  redirect,
} from "@tanstack/react-router";

import type { Me, SessionState } from "@/api/types";
import { takeLinkFragment } from "@/lib/link-fragment";
import { safeNext } from "@/lib/local-path";
import { signedOutHere } from "@/lib/signed-out";

import { askEarly } from "./ask-early";
import { importSearch } from "./import-search";
import { landing, placeLeft } from "./landing";
import { loginSearch, ssoSearch } from "./login-search";
import { forgetCopies, restoreCache } from "./persist";
import { queryClient } from "./query-client";
import { RootLayout } from "./root-layout";
import { latestSession } from "./session";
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
const tags = () => import("@/features/tags");
const assistant = () => import("@/features/ai-settings");
const imports = () => import("@/features/imports");

/** For what is asked ahead of time: whoever needs the answer asks again, and shows a failure. */
const unseen = () => undefined;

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

/** The redirect from `/`: to where the installed app was last, or to the workspace used last. */
function toStart(me: Me) {
  const place = placeLeft(me);
  return place === null ? redirect(landing(me)) : redirect({ href: place.href });
}

const root = createRootRoute({
  beforeLoad: async ({ location }) => {
    // Before anything is asked or loaded, so that the secret of a link is gone from the address
    // even when the server does not answer.
    takeLinkFragment(location);
    askEarly(location.pathname, { auth, shell, tree, page, finder });
    // Who is signed in may be on this browser's disk, with the pages they were looking at.
    await restoreCache();
    return { session: await latestSession() };
  },
  component: RootLayout,
});

const start = createRoute({
  getParentRoute: () => root,
  path: "/",
  beforeLoad: ({ context, location }) => {
    throw toStart(requireMe(context.session, location.href));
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
    // A provider's sign-in ended at a disabled account: what this browser kept of it goes.
    if (search.sso === "account_disabled") void forgetCopies();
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

/**
 * Below the pages, which it reads: the quick switcher, over every screen of the workspace, and
 * the person's favourites in the sidebar. It has no path of its own.
 */
const found = createRoute({
  getParentRoute: () => pages,
  id: "finding",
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
  // The page's own answer is asked for as soon as the code that knows how is there, which was
  // asked for with the first request of the app: next to the screen, and waited for by neither.
  // Pointing at a link to a page runs this too, so the answer is there before the click.
  loader: ({ context: { me }, params: { slug, pageRef } }) => {
    void page()
      .then(({ askForPage }) => askForPage(queryClient, me, slug, pageRef))
      .catch(unseen);
  },
  component: lazyRouteComponent(page, "PageScreen"),
});

const trashed = createRoute({
  getParentRoute: () => found,
  path: "/trash",
  component: lazyRouteComponent(trash, "TrashPage"),
});

const tagged = createRoute({
  getParentRoute: () => found,
  path: "/tags/$tagId",
  component: lazyRouteComponent(tags, "TagPage"),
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

const searchIndex = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/search",
  component: lazyRouteComponent(settings, "SearchIndexPage"),
});

const spaceSettings = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/spaces",
  component: lazyRouteComponent(spaces, "SpacesPage"),
});

const assistantSettings = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/assistant",
  component: lazyRouteComponent(assistant, "AssistantPage"),
});

const orphaned = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/orphans",
  component: lazyRouteComponent(orphans, "OrphansPage"),
});

const importing = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/import",
  // Which import the screen shows, when it is not the one that waits for the reader.
  validateSearch: importSearch,
  component: lazyRouteComponent(imports, "ImportPage"),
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

const adminWorkspaces = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/workspaces",
  component: lazyRouteComponent(admin, "AdminWorkspacesPage"),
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

const adminAssistant = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/assistant",
  component: lazyRouteComponent(assistant, "AssistantAdminPage"),
});

const settingsPages = [
  settingsStart,
  general,
  members,
  groups,
  invites,
  tokens,
  audit,
  searchIndex,
  spaceSettings,
  assistantSettings,
  orphaned,
  importing,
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
          found.addChildren([
            home,
            pageScreen,
            trashed,
            tagged,
            settingsLayout.addChildren(settingsPages),
          ]),
        ]),
      ]),
      profile,
      security,
      instanceAdmin.addChildren([
        adminStart,
        users,
        adminWorkspaces,
        adminAudit,
        adminSso,
        adminAssistant,
      ]),
    ]),
  ]),
]);
