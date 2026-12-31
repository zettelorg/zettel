import { type Browser, expect, type Page } from "@playwright/test";

import type { AcceptInvite } from "../../src/api/types.ts";
import {
  at,
  call,
  itemsIn,
  newPerson,
  ORIGIN,
  pathOf,
  type Person,
  type Plain,
  read,
  workspaceId,
} from "./app.ts";

/** The workspace that these helpers are about: the one that `claim(page, person, "Family")` makes. */
const SLUG = "family";
const W = "/api/workspaces/{workspace_id}";

export const tree = (page: Page) => page.getByRole("tree", { name: "Pages" });
export const row = (page: Page, name: string) =>
  tree(page).getByRole("treeitem", { name, exact: true });
/** The title of the page on the screen, for somebody who may change it. */
export const titleField = (page: Page) => page.getByRole("textbox", { name: "Title", exact: true });
export const heading = (page: Page, name: string) =>
  page.getByRole("main").getByRole("heading", { level: 1, name, exact: true });
export const crumbs = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

/** Run in the page, as text: read at one moment, because a row can go while the next one is asked for. */
const namesOfRows = `[...document.querySelectorAll('[role="tree"][aria-label="Pages"] [role="treeitem"]')]
  .map((row) => ({ name: row.getAttribute("aria-label"), top: row.getBoundingClientRect().top }))
  .sort((a, b) => a.top - b.top)
  .map(({ name }) => name)`;

/** The names of the rows of the tree, top to bottom as they are drawn, also behind an open dialog. */
export async function rows(page: Page): Promise<string[]> {
  const names: unknown = await page.evaluate(namesOfRows);
  return (Array.isArray(names) ? names : []).map(String);
}

/** Chooses `action` from the menu that the right mouse button opens on a row of the tree. */
export async function menuOf(page: Page, name: string, action: string | RegExp): Promise<void> {
  await row(page, name).click({ button: "right" });
  await page.getByRole("menuitem", { name: action, exact: true }).click();
}

/** The address of the page with this id, without a title in it. */
export const pageAddress = (id: string) => `/w/${SLUG}/p/${id.replaceAll("-", "")}`;

/** The id of the page in the address of the browser. */
export function pageIdOf(page: Page): string {
  const hex = /([0-9a-f]{32})$/.exec(new URL(page.url()).pathname)?.[1];
  if (hex === undefined) throw new Error(`no page in ${page.url()}`);
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");
}

/** Makes an account in a browser of its own, with an invite from the person of `admin`. */
export async function join(
  admin: Page,
  browser: Browser,
  person: Person,
  role: "admin" | "member" | "guest",
): Promise<Page> {
  const joined = await newPerson(browser);
  await joinHere(admin, joined, person, role);
  return joined;
}

/** The same in a browser that is there already. Nobody may be signed in to it. */
export async function joinHere(
  admin: Page,
  joined: Page,
  { name, email, password }: Person,
  role: "admin" | "member" | "guest",
): Promise<void> {
  const invite = await call(admin, `POST ${W}/invites`, {
    path: { workspace_id: await workspaceId(admin, SLUG) },
    body: { role, label: name, lifetime: "week" },
  });
  expect(invite.status, JSON.stringify(invite.body)).toBe(201);
  const token =
    pathOf(read(invite.body, "link", "url"))
      .split("#")
      .at(-1) ?? "";
  const data: Plain<AcceptInvite> = {
    token,
    account: { kind: "new", with: { email, display_name: name, password } },
  };
  const accepted = await joined.request.post("/api/auth/invites/accept", {
    data,
    headers: { origin: ORIGIN },
  });
  expect(accepted.status(), await accepted.text()).toBe(200);
  await joined.goto("/");
}

/** The spaces that the person of `page` can open. */
async function spaces(page: Page): Promise<unknown[]> {
  const { body } = await call(page, `GET ${W}/spaces`, {
    path: { workspace_id: await workspaceId(page, SLUG) },
  });
  return itemsIn(body);
}

/** The id of a team space, to put pages in. */
export async function teamSpace(page: Page, name: string): Promise<string> {
  const found = (await spaces(page)).find((space) => read(space, "name") === name);
  return read(found, "id");
}

/** The id of the private space of the person of `page`. */
export async function ownSpace(page: Page): Promise<string> {
  const found = (await spaces(page)).find((space) => read(at(space, "kind"), "kind") === "private");
  return read(found, "id");
}

/** What a page is in. */
export type Parent = { in: "space"; space_id: string } | { in: "page"; page_id: string };

/** How a request says that a page goes there. */
export function within(parent: Parent) {
  return parent.in === "page" ? { parent_page_id: parent.page_id } : { space_id: parent.space_id };
}

/** Makes a page through the API in the name of the person of `page`, and answers with its id. */
export async function makePage(page: Page, title: string, parent: Parent): Promise<string> {
  const { status, body } = await call(page, `POST ${W}/pages`, {
    path: { workspace_id: await workspaceId(page, SLUG) },
    body: { ...within(parent), title },
  });
  expect(status, JSON.stringify(body)).toBe(201);
  return read(body, "id");
}

/** What the server says to the person of `page` about one page: 200, or 404. */
export async function statusOf(page: Page, page_id: string): Promise<number> {
  const workspace_id = await workspaceId(page, SLUG);
  const { status } = await call(page, `GET ${W}/pages/{page_id}`, {
    path: { workspace_id, page_id },
  });
  return status;
}

/**
 * Marks what this browser shows now. The function it gives fails when the browser has loaded the page
 * anew since, so a test can say that something came "without a reload".
 */
export async function withoutReload(page: Page): Promise<() => Promise<void>> {
  await page.evaluate("window.stillHere = true");
  return async () => {
    expect(await page.evaluate("window.stillHere"), "the browser was reloaded").toBe(true);
  };
}

/** Opens the quick switcher and types into it. */
export async function find(page: Page, words: string): Promise<void> {
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("combobox", { name: "Find a page" })).toBeFocused();
  await page.keyboard.type(words);
}

/** What the open switcher lists under `group`. */
export const found = (page: Page, group: "Pages" | "Recent" | "Favourites" | "Similar titles") =>
  page.getByRole("group", { name: group }).getByRole("option");
