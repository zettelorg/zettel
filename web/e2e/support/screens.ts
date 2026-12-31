import { expect, type Locator, type Page } from "@playwright/test";

import { call, signIn } from "./app.ts";
import { menuOf } from "./pages.ts";
import { commentScreens } from "./screens-comments.ts";
import { databaseScreens } from "./screens-databases.ts";
import { dialogOf, type Made, press, rowDialog, type Screen } from "./screen.ts";
import { settingsScreens } from "./settings-screens.ts";
import { tagScreens, tagsOnPage } from "./screens-tags.ts";

export type { Made, Screen };

/** Who looks at nearly everything: she owns the workspace and runs the server. */
export const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const PAGE = "/w/$slug/p/$pageRef";
const TRASH = "/w/$slug/trash";
const MENU = "[role=menu]";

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

/** The part of the share dialog about the public links of the page, once it says what the server says. */
async function publicLinks(page: Page): Promise<Locator> {
  const part = (await share(page)).getByRole("region", { name: "Public links" });
  await part.getByRole("button", { name: "New link…" }).waitFor();
  return part;
}

/** Picks from the menu of the link "Press", which the page has. */
async function ofPress(page: Page, item: string): Promise<void> {
  const part = await publicLinks(page);
  await part.getByRole("button", { name: "Actions for the link “Press”" }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

/** Nobody is signed in where somebody reads by a public link. */
const visiting = { who: "nobody" } as const;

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
  { route: "/app-sign-in", who: "nobody" },
  { route: "/app-sign-in/question", who: "nobody" },
  { route: "/no-workspace", who: "without a workspace" },

  // ── The quick note, which is shown without the app around it ────────────────────────────────────
  { route: "/capture" },
  {
    route: "/capture",
    name: "for a guest, who has no private space",
    who: "guest",
    open: (page) => Promise.resolve(page.getByText(/^You are a guest in Family/)),
  },
  { route: "/capture", name: "without a workspace", who: "without a workspace" },

  // ── By a public link, without an account ────────────────────────────────────────────────────────
  { ...visiting, route: "/shared/$secret", address: ({ shared }) => shared },
  {
    ...visiting,
    route: "/shared/$secret",
    name: "a link that does not work",
    address: () => `/shared/${"0".repeat(64)}`,
  },
  {
    ...visiting,
    route: "/shared/$secret/$pageId",
    address: ({ sharedBelow }) => sharedBelow,
    // The text of the page, with the words for a link to a page that is not shared.
    open: (page) => Promise.resolve(page.getByText("a page that is not shared here")),
  },
  {
    ...visiting,
    route: "/shared/$secret/$pageId",
    name: "a diagram made large",
    address: ({ sharedBelow }) => sharedBelow,
    open: dialogOf(/Show it large\.$/),
  },
  {
    ...visiting,
    route: "/shared/$secret/$pageId",
    name: "a page that the link does not show",
    address: ({ notShared }) => notShared,
  },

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
    name: "the assistant, where nothing is connected",
    open: async (page) => {
      await showSidebar(page);
      await press(page, "Ask the assistant");
      return page.getByRole("complementary", { name: "Assistant" });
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
    name: "about spaces",
    open: async (page) => {
      await showSidebar(page);
      await press(page, "About spaces");
      return page.getByRole("dialog", { name: "About spaces" });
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
    name: "public links",
    open: async (page) => (await publicLinks(page)).getByRole("listitem").getByText("Press"),
  },
  {
    ...onPage,
    name: "no public link",
    address: ({ loose }) => loose,
    open: publicLinks,
  },
  {
    ...onPage,
    name: "a new public link",
    address: ({ loose }) => loose,
    open: async (page) => {
      await (await publicLinks(page)).getByRole("button", { name: "New link…" }).click();
      return page.getByRole("dialog", { name: "New public link" });
    },
  },
  {
    ...onPage,
    name: "changing a public link",
    open: async (page) => {
      await ofPress(page, "Change…");
      return page.getByRole("dialog", { name: "Change the link “Press”" });
    },
  },
  {
    ...onPage,
    name: "a new address for a public link",
    open: async (page) => {
      await ofPress(page, "New address…");
      return page.getByRole("alertdialog");
    },
  },
  {
    ...onPage,
    name: "ending a public link",
    open: async (page) => {
      await ofPress(page, "End link…");
      return page.getByRole("alertdialog");
    },
  },
  {
    ...onPage,
    name: "a move that makes it public",
    address: ({ loose }) => loose,
    open: async (page) => {
      await pageMenu(page, "Move to…");
      const places = page.getByRole("dialog").getByRole("tree", { name: "Where to" });
      await places.getByRole("treeitem", { name: "Plan", exact: true }).click();
      // Other people can open "Plan" than can open this page, which is asked about first.
      const access = page.getByRole("alertdialog", { name: "Move “Notes” to “Plan”?" });
      await access.getByRole("button", { name: "Move", exact: true }).click();
      return page.getByRole("alertdialog", { name: "Make “Notes” public?" });
    },
  },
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
  ...tagsOnPage,
  ...commentScreens,
  ...databaseScreens,
  { route: PAGE, name: "in the trash", address: ({ trashed }) => trashed },
  { route: PAGE, name: "not found", address: () => `/w/family/p/${"0".repeat(32)}` },

  ...tagScreens,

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

  ...settingsScreens,
];
