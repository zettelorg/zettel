import { type Browser, expect, type Page } from "@playwright/test";

import type { ApiRoutes } from "../../src/api/types.ts";

/**
 * Where the browser finds the server. It is `localhost` because the tests run in the server's
 * network namespace, and it must equal the server's `ZETTEL_PUBLIC_URL` (`scripts/ci/e2e.sh`).
 */
export const ORIGIN = "http://localhost:8080";

export interface Person {
  name: string;
  email: string;
  password: string;
}

/** The paths that take a POST, without a placeholder to fill in. */
type PostRoute = Extract<keyof ApiRoutes, `POST ${string}`>;
type PostPath = {
  [Route in PostRoute]: ApiRoutes[Route]["path"] extends null ? Tail<Route> : never;
}[PostRoute];
type Tail<Route extends string> = Route extends `POST ${infer Path}` ? Path : never;

/**
 * A body as it is typed here. Browser tests hold plain text where the app holds a branded id or
 * token, and the server checks it.
 */
type Plain<Body> = Body extends string
  ? Body extends object
    ? string
    : Body
  : { [Key in keyof Body]: Plain<Body[Key]> };

/** Sends JSON as the app does, and keeps the cookie of the answer for the page. */
async function post<Path extends PostPath>(
  page: Page,
  path: Path,
  data: Plain<ApiRoutes[`POST ${Path}`]["body"]>,
): Promise<void> {
  // A browser adds the origin to a write by itself, and the server refuses one without it.
  const answer = await page.request.post(path, { data, headers: { origin: ORIGIN } });
  expect(answer.status(), `POST ${path}: ${await answer.text()}`).toBeLessThan(300);
}

/**
 * Sets the server up with its first account and workspace, and opens the app signed in. It works
 * once in each spec file. A spec about the setup screen opens `/setup#<SETUP_TOKEN>` itself.
 */
export async function claim(page: Page, person: Person, workspace: string): Promise<void> {
  const token = process.env["SETUP_TOKEN"] ?? "";
  if (token === "") throw new Error("the server printed no setup link when it started");
  const { name, email, password } = person;
  const data = { token, email, display_name: name, password, workspace_name: workspace };
  await post(page, "/api/setup", data);
  await page.goto("/");
}

/** Signs in without the form and opens the app. A spec about the sign-in screen fills it in itself. */
export async function signIn(page: Page, { email, password }: Person): Promise<void> {
  await post(page, "/api/auth/login", { email, password });
  await page.goto("/");
}

/** A page in a browser of its own: nothing is shared with other pages, the session included. */
export async function newPerson(browser: Browser): Promise<Page> {
  const context = await browser.newContext();
  return context.newPage();
}
