import { Buffer } from "node:buffer";

import { type Browser, expect, type Locator, type Page } from "@playwright/test";

import { call, newPerson, ORIGIN, pathOf, read, workspaceId } from "./support/app.ts";

/** What the tests of public links share: what a member and a visitor see of one, and how to fill a page. */
const W = "/api/workspaces/{workspace_id}";
export const P = `${W}/pages/{page_id}`;

/** One pixel. */
export const png = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);

export const GONE = "This link does not work any more";
export const MEANS = "Anybody with the link can read this page, without an account";

/** The mark of a public page in the bar above it. */
export const badge = (page: Page) => page.getByRole("banner").getByText("Public", { exact: true });
/** The pages that a visitor can go on to. */
export const inside = (page: Page) => page.getByRole("navigation", { name: "Pages inside" });
export const main = (page: Page) => page.getByRole("main");
export const title = (page: Page, name: string) =>
  page.getByRole("heading", { level: 1, name, exact: true });

export async function path(page: Page, page_id: string) {
  return { workspace_id: await workspaceId(page, "family"), page_id };
}

/** Puts a file on a page and answers with its id. */
export async function upload(
  page: Page,
  page_id: string,
  name: string,
  data: Buffer,
  type: string,
) {
  const { workspace_id } = await path(page, page_id);
  const answer = await page.request.post(
    `/api/workspaces/${workspace_id}/pages/${page_id}/files?name=${name}`,
    { data, headers: { origin: ORIGIN, "content-type": type } },
  );
  expect(answer.status(), await answer.text()).toBe(201);
  return read(await answer.json(), "id");
}

export async function write(page: Page, page_id: string, markdown: string): Promise<void> {
  const written = await call(page, `PUT ${P}/markdown`, {
    path: await path(page, page_id),
    body: { mode: "replace", markdown, expected: null },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
}

/** Opens the share dialog of the page on the screen, and answers with its part about its public links. */
export async function publicPart(page: Page, name: string): Promise<Locator> {
  await page.getByRole("button", { name: "Share", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: `Share “${name}”` });
  return dialog.getByRole("region", { name: "Public links" });
}

/** The button above the list that makes a link. */
export const newLink = (part: Locator) => part.getByRole("button", { name: "New link…" });

/** The row of a link in the list, by what it is called. */
export const linkRow = (part: Locator, name: string) =>
  part.getByRole("listitem").filter({ hasText: name });

/** The dialog with an address that the server keeps: it can be had again, so it holds nobody back. */
export const shownAddress = (page: Page) =>
  page.getByRole("dialog", { name: "Copy the address of the public link" });

/** The dialog with an address that a server without a secret key hands out: it is shown once. */
export const shownOnce = (page: Page) => page.getByRole("dialog", { name: "Copy the public link" });

/** Makes a link with the form above the list. A dialog with its address follows. */
export async function makeLink(page: Page, part: Locator, name: string): Promise<void> {
  await newLink(part).click();
  const form = page.getByRole("dialog", { name: "New public link" });
  await form.getByRole("textbox", { name: "Name" }).fill(name);
  await form.getByRole("button", { name: "Make link" }).click();
}

/** Picks from the menu of a link, which is named after it: `the link “Press”`. */
export async function linkAction(page: Page, part: Locator, called: string, item: string) {
  await part.getByRole("button", { name: `Actions for ${called}` }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

export type Reach = "page" | "page_and_below";

/** Makes a link by the API, and answers with its address and its id. */
export async function link(page: Page, page_id: string, shows: Reach, name: string | null = null) {
  const made = await call(page, `POST ${P}/public-links`, {
    path: await path(page, page_id),
    body: { name, shows, ends_at: null },
  });
  expect(made.status, JSON.stringify(made.body)).toBe(201);
  return { address: pathOf(read(made.body, "address")), id: read(made.body, "link", "id") };
}

/** Somebody who was sent the address and nothing else: a browser without a cookie. */
export async function visitor(browser: Browser) {
  const page = await newPerson(browser);
  const asked: string[] = [];
  const sockets: string[] = [];
  page.on("request", (request) => asked.push(request.url()));
  page.on("websocket", (socket) => sockets.push(socket.url()));
  return { page, asked, sockets };
}

/** What a browser keeps of a visit, as text: read in the page. */
export const kept =
  "JSON.stringify([Object.keys(localStorage), Object.keys(sessionStorage), document.cookie])";
