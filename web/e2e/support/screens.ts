import { expect, type Locator, type Page } from "@playwright/test";

import { call, signIn } from "./app.ts";
import { menuOf } from "./pages.ts";

/** Who looks at nearly everything: she owns the workspace and runs the server. */
export const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** What `a11y.spec.ts` makes before it opens the screens, and what some of their addresses need. */
export interface Made {
  invite: string;
  reset: string;
  /** Pages, by what they are for. */
  page: string;
  trashed: string;
  restricted: string;
}

/** One thing that a person can have in front of them. */
export interface Screen {
  /** The route in `src/app/routes.tsx`: `tooling/screens.test.ts` fails for one that is not here. */
  route: string;
  /** What is open on it, for a screen that is here more than once. */
  name?: string;
  /** Who looks at it, if not Ana. */
  who?: "nobody" | "guest" | "without a workspace";
  /** Its address, if that is more than the route with `family` in it. */
  address?: (made: Made) => string;
  /** Opens what is to be looked at and answers with it. Without one it is the heading of the screen. */
  open?: (page: Page) => Promise<Locator>;
  /** What `expectAccessible` looks at, if not everything. */
  part?: "[role=menu]";
}

const PAGE = "/w/$slug/p/$pageRef";
const TRASH = "/w/$slug/trash";
const MENU = "[role=menu]";
const SETTINGS = "/w/$slug/settings";

const press = (page: Page, name: string | RegExp) => page.getByRole("button", { name }).click();

/** Presses a button and answers with the dialog that it opens. */
const dialogOf = (button: string | RegExp) => async (page: Page) => {
  await press(page, button);
  return page.getByRole("dialog");
};

/** Chooses from the menu of the first row in a list, and answers with the dialog that it opens. */
const rowDialog =
  (subject: string, item: string, role: "dialog" | "alertdialog") => async (page: Page) => {
    await press(page, `Actions for ${subject}`);
    await page.getByRole("menuitem", { name: item, exact: true }).click();
    return page.getByRole(role);
  };

const alert = (button: string | RegExp) => async (page: Page) => {
  await press(page, button);
  return page.getByRole("alertdialog");
};

/** Opens the drawer that holds the sidebar where the window is too narrow for both. */
async function showSidebar(page: Page): Promise<void> {
  const drawer = page.getByRole("button", { name: "Open sidebar" });
  if (await drawer.isVisible()) await drawer.click();
}

/** Chooses from the menu of a page on its own screen. */
async function pageMenu(page: Page, item: string): Promise<void> {
  await press(page, "Page actions");
  await page.getByRole("menuitem", { name: item }).click();
}

async function share(page: Page): Promise<Locator> {
  await page.getByRole("button", { name: "Share", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("list", { name: "Who can open this page" }).getByText("Ana").waitFor();
  return dialog;
}

const onPage = { route: PAGE, address: (made: Made) => made.page };
const settings = (page: string) => `${SETTINGS}/${page}`;

export const screens: readonly Screen[] = [
  // ── Before somebody is signed in ────────────────────────────────────────────────────────────────
  { route: "/setup", who: "nobody" },
  { route: "/login", who: "nobody" },
  {
    route: "/login",
    name: "after a wrong password",
    who: "nobody",
    open: async (page) => {
      await page.getByLabel("Email address").fill("ana@example.org");
      await page.getByLabel("Password", { exact: true }).fill("not the password");
      await press(page, "Sign in");
      return page.getByRole("alert");
    },
  },
  { route: "/reset", who: "nobody", address: ({ reset }) => reset },
  { route: "/invite", who: "nobody", address: ({ invite }) => invite },
  { route: "/connect", who: "nobody" },
  { route: "/no-workspace", who: "without a workspace" },

  // ── The shell ───────────────────────────────────────────────────────────────────────────────────
  { route: "/w/$slug/" },
  { route: "/w/$slug/", name: "as a guest", who: "guest" },
  {
    route: "/w/$slug/",
    name: "sidebar",
    open: async (page) => {
      await showSidebar(page);
      return page.getByRole("tree", { name: "Pages" });
    },
  },
  {
    route: "/w/$slug/",
    name: "workspace menu",
    part: MENU,
    open: async (page) => {
      await showSidebar(page);
      await press(page, /switch workspace$/);
      return page.getByRole("menu");
    },
  },
  {
    route: "/w/$slug/",
    name: "new workspace",
    open: async (page) => {
      await showSidebar(page);
      await press(page, /switch workspace$/);
      await page.getByRole("menuitem", { name: "New workspace…" }).click();
      return page.getByRole("dialog", { name: "New workspace" });
    },
  },
  {
    route: "/w/$slug/",
    name: "account menu",
    part: MENU,
    open: async (page) => {
      await press(page, "Account: Ana");
      return page.getByRole("menu");
    },
  },
  {
    route: "/w/$slug/",
    name: "menu of a page in the tree",
    part: MENU,
    open: async (page) => {
      await showSidebar(page);
      await page.getByRole("treeitem", { name: "Plan", exact: true }).click({ button: "right" });
      return page.getByRole("menu");
    },
  },
  {
    route: "/w/$slug/",
    name: "renaming in the tree",
    open: async (page) => {
      await showSidebar(page);
      await menuOf(page, "Plan", /^Rename/);
      return page.getByRole("textbox", { name: "Title of the page" });
    },
  },
  {
    route: "/w/$slug/",
    name: "switcher",
    open: async (page) => {
      await page.keyboard.press("Control+k");
      await page.keyboard.type("bugdet");
      return page.getByRole("option", { name: /Budget/ });
    },
  },
  {
    route: "/w/$slug/",
    name: "sign in again",
    open: async (page) => {
      // A session of its own, because the other screens go on with hers, which signing in with it would
      // end. The end of this one is told to the open page.
      await page.context().clearCookies();
      await signIn(page, ana);
      await page.getByRole("heading", { level: 1, name: "Family" }).waitFor();
      expect((await call(page, "POST /api/auth/logout")).status).toBe(204);
      return page.getByRole("dialog", { name: "Sign in again" });
    },
  },

  // ── A page ──────────────────────────────────────────────────────────────────────────────────────
  onPage,
  { ...onPage, name: "as a guest", who: "guest" },
  {
    ...onPage,
    name: "icons",
    open: async (page) => {
      await press(page, /^(Add|Change) icon/);
      return page.getByRole("gridcell").first();
    },
  },
  {
    ...onPage,
    name: "menu",
    part: MENU,
    open: async (page) => {
      await press(page, "Page actions");
      return page.getByRole("menu");
    },
  },
  {
    ...onPage,
    name: "move to",
    open: async (page) => {
      await pageMenu(page, "Move to…");
      return page.getByRole("dialog").getByRole("tree");
    },
  },
  {
    ...onPage,
    name: "a move that changes who can open it",
    open: async (page) => {
      await pageMenu(page, "Move to…");
      const places = page.getByRole("dialog").getByRole("tree", { name: "Where to" });
      await places.getByRole("treeitem", { name: "Private", exact: true }).click();
      return page.getByRole("alertdialog");
    },
  },
  { ...onPage, name: "share", open: share },
  {
    ...onPage,
    name: "sharing with somebody",
    open: async (page) => {
      const dialog = await share(page);
      await dialog.getByRole("textbox", { name: "Add people or groups" }).fill("bob");
      return dialog.getByRole("button", { name: "Add Bob" });
    },
  },
  {
    ...onPage,
    name: "restricting",
    open: async (page) => {
      const dialog = await share(page);
      await dialog.getByRole("switch", { name: "Restrict this page" }).click();
      return dialog.getByRole("radio", { name: "Only me" });
    },
  },
  {
    ...onPage,
    name: "inviting a guest",
    open: async (page) => {
      const dialog = await share(page);
      const who = dialog.getByRole("textbox", { name: "Add people or groups" });
      await who.fill("new@example.org");
      await dialog.getByRole("button", { name: "Invite new@example.org as a guest…" }).click();
      return page.getByRole("dialog", { name: "Invite a guest" });
    },
  },
  {
    ...onPage,
    name: "no longer restricting",
    address: ({ restricted }) => restricted,
    open: async (page) => {
      const dialog = await share(page);
      await dialog.getByRole("switch", { name: "Restrict this page" }).click();
      return page.getByRole("alertdialog");
    },
  },
  { route: PAGE, name: "in the trash", address: ({ trashed }) => trashed },
  { route: PAGE, name: "not found", address: () => `/w/family/p/${"0".repeat(32)}` },

  // ── The trash ───────────────────────────────────────────────────────────────────────────────────
  { route: TRASH },
  {
    route: TRASH,
    name: "choosing a place",
    open: dialogOf("Restore Old costs"),
  },
  {
    route: TRASH,
    name: "deleting for good",
    open: rowDialog("Old plan", "Delete for good…", "alertdialog"),
  },

  // ── The settings of a workspace ─────────────────────────────────────────────────────────────────
  { route: settings("general") },
  { route: settings("general"), name: "leaving", open: alert("Leave workspace…") },
  { route: settings("general"), name: "deleting", open: dialogOf("Delete workspace…") },
  { route: settings("members") },
  {
    route: settings("members"),
    name: "removing somebody",
    open: rowDialog("Bob", "Remove from workspace…", "alertdialog"),
  },
  { route: settings("groups") },
  { route: settings("groups"), name: "new", open: dialogOf("New group") },
  {
    route: settings("groups"),
    name: "renaming",
    open: rowDialog("Staff", "Rename…", "dialog"),
  },
  { route: settings("groups"), name: "members", open: dialogOf("Members of Staff") },
  {
    route: settings("groups"),
    name: "deleting",
    open: rowDialog("Staff", "Delete…", "alertdialog"),
  },
  { route: settings("invites") },
  { route: settings("invites"), name: "new", open: dialogOf("New invite") },
  {
    route: settings("invites"),
    name: "the link of a new one",
    open: async (page) => {
      await press(page, "New invite");
      await press(page, "Create invite");
      return page.getByRole("textbox", { name: "Invite link" });
    },
  },
  {
    route: settings("invites"),
    name: "a new link",
    open: rowDialog("“Dora”", "Make a new link…", "alertdialog"),
  },
  {
    route: settings("invites"),
    name: "revoking",
    open: rowDialog("“Dora”", "Revoke…", "alertdialog"),
  },
  { route: settings("tokens") },
  { route: settings("tokens"), name: "new", open: dialogOf("New token") },
  { route: settings("tokens"), name: "revoking", open: alert("Revoke Backup") },
  { route: settings("audit") },
  { route: settings("spaces") },
  { route: settings("spaces"), name: "new", open: dialogOf("New space") },
  {
    route: settings("spaces"),
    name: "who can open it",
    open: rowDialog("General", "Who can open it…", "dialog"),
  },
  {
    route: settings("spaces"),
    name: "its icon",
    open: rowDialog("General", "Change icon…", "dialog"),
  },
  {
    route: settings("spaces"),
    name: "renaming",
    open: rowDialog("General", "Rename…", "dialog"),
  },
  {
    route: settings("spaces"),
    name: "deleting",
    open: rowDialog("General", "Delete…", "alertdialog"),
  },
  { route: settings("orphans") },
  { route: settings("orphans"), name: "taking over", open: dialogOf(/^Take over/) },

  // ── The account, and the server ─────────────────────────────────────────────────────────────────
  { route: "/account/profile" },
  { route: "/account/security" },
  { route: "/admin/users" },
  {
    route: "/admin/users",
    name: "disabling somebody",
    open: rowDialog("Bob", "Disable account…", "alertdialog"),
  },
  {
    route: "/admin/users",
    name: "a reset link",
    open: rowDialog("Bob", "Make a reset link…", "alertdialog"),
  },
  { route: "/admin/audit" },
  { route: "/admin/sso" },
];
