import {
  createRootRoute,
  createRoute,
  lazyRouteComponent,
  notFound,
  redirect,
} from "@tanstack/react-router";

import { takeLinkFragment } from "@/lib/link-fragment";

import { askEarly } from "./ask-early";
import * as code from "./code";
import { requireMe, toStart } from "./entry";
import { importSearch } from "./import-search";
import { landing } from "./landing";
import { loginSearch, ssoSearch } from "./login-search";
import { forgetCopies, restoreCache } from "./persist";
import { queryClient } from "./query-client";
import { RootLayout } from "./root-layout";
import { latestSession } from "./session";
import { WorkspaceLayout } from "./workspace";

/** For what is asked ahead of time: whoever needs the answer asks again, and shows a failure. */
const unseen = () => undefined;

const root = createRootRoute({
  beforeLoad: async ({ location }) => {
    // Before anything is asked or loaded, so that the secret of a link is gone from the address
    // even when the server does not answer.
    takeLinkFragment(location);
    askEarly(location.pathname, code);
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
  component: lazyRouteComponent(code.auth, "SetupPage"),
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
      void code
        .sso()
        .then(({ announceFailure }) => announceFailure(failure, queryClient))
        .catch(() => undefined);
    }
    throw redirect({ href: search.next ?? "/" });
  },
  component: lazyRouteComponent(code.auth, "LoginPage"),
});

const reset = createRoute({
  getParentRoute: () => root,
  path: "/reset",
  component: lazyRouteComponent(code.auth, "ResetPage"),
});

const invite = createRoute({
  getParentRoute: () => root,
  path: "/invite",
  component: lazyRouteComponent(code.auth, "InvitePage"),
});

/** The question before an account is connected. Whoever comes with a password is not signed in yet. */
const connect = createRoute({
  getParentRoute: () => root,
  path: "/connect",
  component: lazyRouteComponent(code.sso, "ConnectPage"),
});

/**
 * What the desktop app opens in the browser of the system, to sign in there for the app, and the
 * question before the app is let in. Who is signed in in the browser has nothing to do with it.
 */
const appSignIn = createRoute({
  getParentRoute: () => root,
  path: "/app-sign-in",
  component: lazyRouteComponent(code.sso, "AppSignInPage"),
});

const appQuestion = createRoute({
  getParentRoute: () => root,
  path: "/app-sign-in/question",
  component: lazyRouteComponent(code.sso, "AppQuestionPage"),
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
  component: lazyRouteComponent(code.auth, "NoWorkspacePage"),
});

/**
 * A note that becomes a page in the private space of the person. It stands without the shell, so
 * that it is there at once, also in the small window that the desktop app opens for it.
 */
const quickNote = createRoute({
  getParentRoute: () => signedIn,
  path: "/capture",
  component: lazyRouteComponent(code.capture, "CaptureScreen"),
});

/** Everything below is drawn in the shell, "not found" and a failed screen included. */
const framed = createRoute({
  getParentRoute: () => signedIn,
  id: "shell",
  component: lazyRouteComponent(code.shell, "Shell"),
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
  component: lazyRouteComponent(code.tree, "PagesLayout"),
});

/**
 * Below the pages, which it reads: the quick switcher, over every screen of the workspace, and
 * the person's favourites in the sidebar. It has no path of its own.
 */
const found = createRoute({
  getParentRoute: () => pages,
  id: "finding",
  component: lazyRouteComponent(code.finder, "FinderLayout"),
});

const home = createRoute({
  getParentRoute: () => found,
  path: "/",
  component: lazyRouteComponent(code.personal, "HomePanel"),
});

const pageScreen = createRoute({
  getParentRoute: () => found,
  path: "/p/$pageRef",
  // The page's own answer is asked for as soon as the code that knows how is there, which was
  // asked for with the first request of the app: next to the screen, and waited for by neither.
  // Pointing at a link to a page runs this too, so the answer is there before the click.
  loader: ({ context: { me }, params: { slug, pageRef } }) => {
    void code
      .page()
      .then(({ askForPage }) => askForPage(queryClient, me, slug, pageRef))
      .catch(unseen);
  },
  component: lazyRouteComponent(code.page, "PageScreen"),
});

const trashed = createRoute({
  getParentRoute: () => found,
  path: "/trash",
  component: lazyRouteComponent(code.trash, "TrashPage"),
});

const tagged = createRoute({
  getParentRoute: () => found,
  path: "/tags/$tagId",
  component: lazyRouteComponent(code.tags, "TagPage"),
});

const settingsLayout = createRoute({
  getParentRoute: () => found,
  path: "/settings",
  component: lazyRouteComponent(code.settings, "SettingsLayout"),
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
  component: lazyRouteComponent(code.settings, "GeneralPage"),
});

const members = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/members",
  component: lazyRouteComponent(code.settings, "MembersPage"),
});

const groups = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/groups",
  component: lazyRouteComponent(code.settings, "GroupsPage"),
});

const invites = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/invites",
  component: lazyRouteComponent(code.settings, "InvitesPage"),
});

const publicLinks = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/links",
  component: lazyRouteComponent(code.settings, "PublicLinksPage"),
});

const tokens = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/tokens",
  component: lazyRouteComponent(code.settings, "TokensPage"),
});

const audit = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/audit",
  component: lazyRouteComponent(code.settings, "AuditPageView"),
});

const searchIndex = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/search",
  component: lazyRouteComponent(code.settings, "SearchIndexPage"),
});

const spaceSettings = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/spaces",
  component: lazyRouteComponent(code.spaces, "SpacesPage"),
});

const assistantSettings = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/assistant",
  component: lazyRouteComponent(code.assistant, "AssistantPage"),
});

const orphaned = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/orphans",
  component: lazyRouteComponent(code.orphans, "OrphansPage"),
});

const importing = createRoute({
  getParentRoute: () => settingsLayout,
  path: "/import",
  // Which import the screen shows, when it is not the one that waits for the reader.
  validateSearch: importSearch,
  component: lazyRouteComponent(code.imports, "ImportPage"),
});

const profile = createRoute({
  getParentRoute: () => framed,
  path: "/account/profile",
  component: lazyRouteComponent(code.account, "ProfilePage"),
});

const security = createRoute({
  getParentRoute: () => framed,
  path: "/account/security",
  // Connecting a provider leads back here, with the reason when it failed.
  validateSearch: ssoSearch,
  component: lazyRouteComponent(code.account, "SecurityPage"),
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
  component: lazyRouteComponent(code.admin, "UsersPage"),
});

const adminWorkspaces = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/workspaces",
  component: lazyRouteComponent(code.admin, "AdminWorkspacesPage"),
});

const adminAudit = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/audit",
  component: lazyRouteComponent(code.admin, "AdminAuditPage"),
});

const adminSso = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/sso",
  component: lazyRouteComponent(code.sso, "SsoAdminPage"),
});

const adminAssistant = createRoute({
  getParentRoute: () => instanceAdmin,
  path: "/assistant",
  component: lazyRouteComponent(code.assistant, "AssistantAdminPage"),
});

const settingsPages = [
  settingsStart,
  general,
  members,
  groups,
  invites,
  publicLinks,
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
  appSignIn,
  appQuestion,
  signedIn.addChildren([
    noWorkspace,
    quickNote,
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
