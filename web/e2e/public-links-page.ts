import { Buffer } from "node:buffer";

import { type Browser, expect, type Locator, type Page } from "@playwright/test";

import { call, newPerson, ORIGIN, read, workspaceId } from "./support/app.ts";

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

/** Opens the share dialog of the page on the screen, and answers with its part about the public link. */
export async function publicPart(page: Page, name: string): Promise<Locator> {
  await page.getByRole("button", { name: "Share", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: `Share “${name}”` });
  return dialog.getByRole("region", { name: "Public link" });
}

export const toggle = (part: Locator) =>
  part.getByRole("switch", { name: "Share with a public link" });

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
