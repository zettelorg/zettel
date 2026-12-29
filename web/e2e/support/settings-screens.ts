import { expect, type Locator, type Page } from "@playwright/test";

import { call, read } from "./app.ts";
import { alert, dialogOf, press, rowDialog, type Screen } from "./screen.ts";
import { importScreens } from "./screens-import.ts";

const SETTINGS = "/w/$slug/settings";
const settings = (page: string) => `${SETTINGS}/${page}`;

/** Chooses from a list that opens below its field. */
async function choose(page: Page, within: Locator, field: string, option: string): Promise<void> {
  await within.getByRole("combobox", { name: field }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
}

/** Opens the form for a new token, and fills in what it needs: a name, and where the token may go. */
async function newToken(page: Page): Promise<Locator> {
  await press(page, "New token");
  const form = page.getByRole("dialog", { name: "New token" });
  await form.getByLabel("Name").fill("Claude Code on the laptop");
  await choose(page, form, "Where may it go?", "The whole workspace");
  return form;
}

const WHICH = "Which program do you want to connect?";

/** Opens the lines for a token that is there, says which program, and answers with a part of its steps. */
const connecting = (program: string, part: (dialog: Locator) => Locator) => async (page: Page) => {
  const dialog = await rowDialog("Backup", "Connect a program…", "dialog")(page);
  await choose(page, dialog, WHICH, program);
  return part(dialog);
};

/**
 * Disables the account with this name, if it is not, and shows the list of accounts as it is then. Every
 * screen is opened several times, and enabling an account for one of them leaves it enabled.
 */
async function disabled(page: Page, name: string): Promise<void> {
  const { body } = await call(page, "GET /api/admin/users");
  const all: unknown[] = Array.isArray(body) ? body : [];
  const user = all.find((one) => read(one, "display_name") === name);
  if (read(user, "account", "status") === "enabled") {
    const change = await call(page, "PATCH /api/admin/users/{user_id}", {
      path: { user_id: read(user, "id") },
      body: { change: "disable" },
    });
    expect(change.status).toBe(200);
  }
  await page.reload();
  await page
    .getByRole("row", { name: new RegExp(`^${name}`) })
    .getByText("Disabled")
    .waitFor();
}

/** The settings of a workspace, the account, and the server. */
export const settingsScreens: readonly Screen[] = [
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
  { route: settings("links") },
  {
    route: settings("links"),
    name: "ending one",
    open: rowDialog("the public link “Press” of “Plan”", "End link…", "alertdialog"),
  },
  {
    route: settings("links"),
    name: "turning them off",
    open: async (page) => {
      await page.getByRole("switch", { name: "Allow public links" }).click();
      return page.getByRole("alertdialog");
    },
  },
  { route: settings("assistant") },
  {
    route: settings("assistant"),
    name: "opening a private space",
    open: alert("Open Private"),
  },
  { route: settings("tokens") },
  { route: settings("tokens"), name: "new", open: dialogOf("New token") },
  {
    route: settings("tokens"),
    name: "new, for AI assistants everywhere",
    open: async (page) => {
      const form = await newToken(page);
      await choose(page, form, "What it may do", "Read and write");
      await form.getByRole("checkbox", { name: /^AI assistants may write/ }).check();
      return form.getByRole("note").filter({ hasText: "An AI client with this token" });
    },
  },
  {
    route: settings("tokens"),
    name: "a new one, and which program to connect with it",
    open: async (page) => {
      const form = await newToken(page);
      await form.getByRole("button", { name: "Create token" }).click();
      await page.getByRole("textbox", { name: "Token", exact: true }).waitFor();
      return page.getByRole("combobox", { name: WHICH });
    },
  },
  {
    route: settings("tokens"),
    name: "a new one, for Claude Code",
    open: async (page) => {
      const form = await newToken(page);
      await form.getByRole("button", { name: "Create token" }).click();
      const shown = page.getByRole("dialog", { name: "Copy your new token" });
      await choose(page, shown, WHICH, "Claude Code");
      return shown.getByRole("region", { name: "With one command" });
    },
  },
  {
    route: settings("tokens"),
    name: "connecting Claude Desktop",
    open: connecting("Claude Desktop", (dialog) =>
      dialog.getByRole("textbox", { name: "What goes into the file" }),
    ),
  },
  {
    route: settings("tokens"),
    name: "connecting claude.ai",
    // The server of these tests is at http://localhost, where claude.ai does not get to.
    open: connecting("claude.ai", (dialog) =>
      dialog.getByRole("button", { name: "Show Claude Code instead" }),
    ),
  },
  {
    route: settings("tokens"),
    name: "connecting Codex",
    open: connecting("Codex", (dialog) =>
      dialog.getByRole("textbox", { name: "The variable with the token" }),
    ),
  },
  {
    route: settings("tokens"),
    name: "connecting another program",
    open: connecting("Another program or service", (dialog) =>
      dialog.getByRole("textbox", { name: "Header" }),
    ),
  },
  {
    route: settings("tokens"),
    name: "what a program did",
    open: async (page) => {
      // Below the tokens, so further down than a phone shows at first.
      const back = page.getByRole("button", { name: "Move back “Imported”" });
      await back.scrollIntoViewIfNeeded();
      return back;
    },
  },
  {
    route: settings("tokens"),
    name: "revoking",
    open: rowDialog("Backup", "Revoke…", "alertdialog"),
  },
  { route: settings("audit") },
  { route: settings("search") },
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
  ...importScreens,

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
    name: "enabling somebody",
    open: async (page) => {
      await disabled(page, "Eve");
      return rowDialog("Eve", "Enable account…", "alertdialog")(page);
    },
  },
  {
    route: "/admin/users",
    name: "after enabling somebody",
    open: async (page) => {
      await disabled(page, "Eve");
      const asked = await rowDialog("Eve", "Enable account…", "alertdialog")(page);
      await asked.getByRole("button", { name: "Enable account" }).click();
      return page.getByRole("note").filter({ hasText: "The account of Eve is enabled." });
    },
  },
  {
    route: "/admin/users",
    name: "a reset link",
    open: rowDialog("Bob", "Make a reset link…", "alertdialog"),
  },
  { route: "/admin/workspaces" },
  {
    route: "/admin/workspaces",
    name: "deleting one",
    open: rowDialog("Family", "Delete workspace…", "dialog"),
  },
  { route: "/admin/audit" },
  { route: "/admin/sso" },
  { route: "/admin/assistant" },
  {
    route: "/admin/assistant",
    name: "a new connection",
    open: dialogOf("New connection"),
  },
];
