import {
  type APIResponse,
  type Browser,
  type BrowserContextOptions,
  expect,
  type Page,
} from "@playwright/test";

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
 * What crosses the wire as it is typed here, a body or an answer that a test makes up. Browser tests hold
 * plain text where the app holds a branded id or token.
 */
export type Plain<Body> = Body extends string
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

type Route = keyof ApiRoutes;

/** What a route takes, as a test writes it. A route without a part takes none. */
interface CallInput<R extends Route> {
  path?: Plain<ApiRoutes[R]["path"]>;
  query?: Record<string, string>;
  body?: Plain<ApiRoutes[R]["body"]>;
}

/** An answer of the API. `body` is its JSON, or `null` when it has none. */
export interface Answer {
  status: number;
  body: unknown;
}

async function toAnswer(answer: APIResponse): Promise<Answer> {
  const text = await answer.text();
  let body: unknown = null;
  try {
    body = JSON.parse(text);
  } catch {
    // Not JSON: a 204, or a page from something that is not the API.
  }
  return { status: answer.status(), body };
}

/** Where each page's answers are kept, for the checks that nothing leaked. */
const heard = new WeakMap<Page, string[]>();

/**
 * Starts to keep in `answers` what the server answers this page with: in the app, through `call`
 * and through `fetchAs`. One list can take the pages of all the browsers of one person.
 */
export function listen(page: Page, answers: string[]): void {
  heard.set(page, answers);
  page.on("response", (response) => {
    if (!new URL(response.url()).pathname.startsWith("/api/")) return;
    // A redirect and a cancelled request have no body to read.
    response.text().then(
      (text) => answers.push(`${response.url()}\n${text}`),
      () => undefined,
    );
  });
}

/** Keeps an answer that came some other way, as to a request with an API token. */
export async function keep(answers: string[], answer: APIResponse): Promise<APIResponse> {
  answers.push(`${answer.url()}\n${await answer.text()}`);
  return answer;
}

/** A plain GET as the person of this page, for an address that is not one of the typed routes. */
export async function fetchAs(page: Page, address: string): Promise<APIResponse> {
  const answer = await page.request.get(address, { headers: { origin: ORIGIN } });
  const answers = heard.get(page);
  return answers === undefined ? answer : keep(answers, answer);
}

/**
 * Run in the page, as text, because these tests are compiled without the browser's types: how many
 * pixels the page, and each thing that scrolls in it, is wider than its box.
 */
const overflowOfThePage =
  "[document.documentElement, ...document.querySelectorAll('main')].map((box) => box.scrollWidth - box.clientWidth)";

/** How many pixels the widest of them is too wide. Nothing measured counts as too wide. */
async function widest(page: Page): Promise<number> {
  const measured: unknown = await page.evaluate(overflowOfThePage);
  const overflow = (Array.isArray(measured) ? measured : []).filter(
    (pixels) => typeof pixels === "number",
  );
  return overflow.length === 0 ? Number.POSITIVE_INFINITY : Math.max(...overflow);
}

/**
 * Run in the page, as text like the one above: how many pixels the page is higher than the window
 * although its main area scrolls by itself. The page would scroll as well then, and the sidebar with it.
 */
const heightBesideTheMain =
  "[...document.querySelectorAll('main')].some((main) => getComputedStyle(main).overflowY === 'auto') ? document.documentElement.scrollHeight - document.documentElement.clientHeight : 0";

/**
 * Fails when the page, or what scrolls in it, is wider than the window, or when the page scrolls
 * beside its main area. A window that was just given another size is drawn anew a moment later, so
 * this waits until it fits.
 */
export async function expectFits(page: Page): Promise<void> {
  await expect
    .poll(() => widest(page), { message: "pixels that do not fit the width" })
    .toBeLessThanOrEqual(0);
  await expect
    .poll(() => page.evaluate(heightBesideTheMain), { message: "pixels that the page scrolls" })
    .toBe(0);
}

/**
 * Asks the API as the person of this page, with their cookie, for what has no screen in a test:
 *
 *     const { status, body } = await call(page, "POST /api/workspaces/{workspace_id}/invites", {
 *       path: { workspace_id }, body: { role: "member", label: "", lifetime: "week" } });
 *
 * It answers with whatever status came back, so a test can expect a refusal.
 */
export async function call<R extends Route>(
  page: Page,
  route: R,
  { path, query, body }: CallInput<R> = {},
): Promise<Answer> {
  const [method = "", template = ""] = route.split(" ");
  const values = new Map<string, unknown>(Object.entries(path ?? {}));
  const address = template.replace(/\{(\w+)\}/g, (_match, name: string) =>
    encodeURIComponent(String(values.get(name))),
  );
  const answer = await page.request.fetch(address, {
    method,
    headers: { origin: ORIGIN },
    ...(query !== undefined && { params: query }),
    ...(body !== undefined && body !== null && { data: body }),
  });
  const read = await toAnswer(answer);
  heard.get(page)?.push(`${answer.url()}\n${JSON.stringify(read.body)}`);
  return read;
}

/** The names and values of an object from an answer, and none for anything else. */
export function entriesOf(value: unknown): [string, unknown][] {
  return typeof value === "object" && value !== null ? Object.entries(value) : [];
}

/** What an answer has under `key`, or `undefined`. */
export function at(value: unknown, key: string): unknown {
  return entriesOf(value).find(([name]) => name === key)?.[1];
}

/** What is in a list that the server has answered with, and nothing for any other answer. */
export function itemsIn(body: unknown): unknown[] {
  const items = at(body, "items");
  return Array.isArray(items) ? items : [];
}

/** The text at `keys` in an answer: `read(body, "link", "url")`. Fails when there is none. */
export function read(body: unknown, ...keys: string[]): string {
  const value = keys.reduce(at, body);
  if (typeof value !== "string") {
    throw new Error(`no text at ${keys.join(".")} in ${JSON.stringify(body)}`);
  }
  return value;
}

/** The account of this page, as the server knows it. */
export async function whoAmI(page: Page): Promise<{ id: string; workspaces: unknown }> {
  const { body } = await call(page, "GET /api/session");
  const me = at(body, "me");
  return { id: read(me, "user_id"), workspaces: at(me, "workspaces") };
}

/** The id of the workspace with this address, among those of the page's account. */
export async function workspaceId(page: Page, slug: string): Promise<string> {
  const { workspaces } = await whoAmI(page);
  const all: unknown[] = Array.isArray(workspaces) ? workspaces : [];
  const found = all.find((one) => read(one, "slug") === slug);
  return read(found, "id");
}

/** The link that a new server prints for its first visitor, as a path with its fragment. */
export function setupLink(): string {
  const token = process.env["SETUP_TOKEN"] ?? "";
  if (token === "") throw new Error("the server printed no setup link when it started");
  return `/setup#${token}`;
}

/** A link from the server, as a path of the app: the test's browser knows the origin already. */
export function pathOf(link: string): string {
  const { pathname, search, hash } = new URL(link);
  return pathname + search + hash;
}

/** Fills in name, address and password, where a page asks for a new account. */
export async function fillAccount(page: Page, { name, email, password }: Person): Promise<void> {
  await page.getByLabel("Your name").fill(name);
  await page.getByLabel("Email address").fill(email);
  await page.getByLabel("Password", { exact: true }).fill(password);
}

/** Signs in through the form of the sign-in page or of the dialog, whichever is showing. */
export async function fillSignIn(page: Page, { email, password }: Person): Promise<void> {
  await page.getByLabel("Email address").fill(email);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
}

/** Opens the workspace switcher of the shell, expects exactly these workspaces in it, and closes it. */
export async function expectWorkspaces(page: Page, names: readonly string[]): Promise<void> {
  await page.getByRole("button", { name: /switch workspace$/ }).click();
  const listed = page.getByRole("group", { name: "Workspaces" }).getByRole("menuitem");
  await expect(listed).toHaveCount(names.length);
  for (const [index, name] of names.entries()) {
    await expect(listed.nth(index)).toHaveAccessibleName(name);
  }
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toBeHidden();
}

/**
 * Sets the server up with its first account and workspace, and signs the page in as that account,
 * without opening the app. It works once in each spec file.
 */
export async function setUp(page: Page, person: Person, workspace: string): Promise<void> {
  const token = process.env["SETUP_TOKEN"] ?? "";
  if (token === "") throw new Error("the server printed no setup link when it started");
  const { name, email, password } = person;
  const data = { token, email, display_name: name, password, workspace_name: workspace };
  await post(page, "/api/setup", data);
}

/**
 * Sets the server up with its first account and workspace, and opens the app signed in. It works
 * once in each spec file. A spec about the setup screen opens `/setup#<SETUP_TOKEN>` itself.
 */
export async function claim(page: Page, person: Person, workspace: string): Promise<void> {
  await setUp(page, person, workspace);
  await page.goto("/");
}

/** The account that `scripts/ci/e2e.sh` made on a server it filled: Ana, who owns Family. */
export function seeded(): Person {
  const [email, password] = [process.env["SEEDED_EMAIL"], process.env["SEEDED_PASSWORD"]];
  if (email === undefined || password === undefined) throw new Error("the server was not filled");
  return { name: "Ana", email, password };
}

/** Signs in without the form and opens the app. A spec about the sign-in screen fills it in itself. */
export async function signIn(page: Page, { email, password }: Person): Promise<void> {
  await post(page, "/api/auth/login", { email, password, kind: "browser" });
  await page.goto("/");
}

/** A page in a browser of its own: nothing is shared with other pages, the session included. */
export async function newPerson(
  browser: Browser,
  options: BrowserContextOptions = {},
): Promise<Page> {
  const context = await browser.newContext(options);
  return context.newPage();
}
