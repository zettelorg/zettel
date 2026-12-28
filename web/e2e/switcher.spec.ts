import { expect, test, type Page } from "@playwright/test";

import { call, claim, expectFits, read, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { row, tree } from "./support/pages.ts";
import { answer, line } from "./support/search.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const titles = [
  "Budget 2026",
  "Budget plan",
  "Apple pie",
  "Crème brûlée",
  "Übersicht Straße",
  "Zebra crossing",
  "Yak shaving",
];

const box = (page: Page) => page.getByRole("combobox", { name: "Find a page" });
const group = (page: Page, name: string) => page.getByRole("group", { name });

/** Every request to the API from now on, as `METHOD /path`. */
function requests(page: Page): string[] {
  const sent: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (pathname.startsWith("/api/")) sent.push(`${request.method()} ${pathname}`);
  });
  return sent;
}

/** Makes the pages of this file through the API, in the first space, and returns their ids. */
async function makePages(page: Page): Promise<Map<string, string>> {
  const workspace_id = await workspaceId(page, "family");
  const spaces = await call(page, "GET /api/workspaces/{workspace_id}/spaces", {
    path: { workspace_id },
  });
  const first: unknown = Array.isArray(spaces.body) ? spaces.body[0] : undefined;
  const space_id = read(first, "id");
  const made = new Map<string, string>();
  for (const title of titles) {
    const { status, body } = await call(page, "POST /api/workspaces/{workspace_id}/pages", {
      path: { workspace_id },
      body: { parent: { in: "space", space_id }, order: { to: "last" }, title, icon: null },
    });
    expect(status).toBe(201);
    made.set(title, read(body, "node", "id"));
  }
  return made;
}

/** The keys of what the app keeps in this browser's database. */
function savedKeys(page: Page): Promise<unknown> {
  return page.evaluate(`new Promise((resolve) => {
    const open = indexedDB.open("keyval-store");
    open.onerror = () => resolve(["no database"]);
    open.onsuccess = () => {
      const names = [...open.result.objectStoreNames];
      if (!names.includes("keyval")) return resolve([]);
      const keys = open.result.transaction("keyval").objectStore("keyval").getAllKeys();
      keys.onsuccess = () => resolve(keys.result);
    };
  })`);
}

async function openSwitcher(page: Page): Promise<void> {
  await page.keyboard.press("Control+k");
  await expect(box(page)).toBeFocused();
}

test("Ana finds a page by a misspelt title, with the matcher that runs in the browser", async ({
  page,
}) => {
  const loaded: string[] = [];
  const refused: string[] = [];
  page.on("response", (response) => {
    if (/\.wasm$|worker-.*\.js$/.test(new URL(response.url()).pathname)) {
      loaded.push(`${response.status()} ${response.headers()["content-security-policy"] ?? ""}`);
    }
  });
  page.on("console", (message) => {
    if (/Content Security Policy|WebAssembly/i.test(message.text())) refused.push(message.text());
  });
  await claim(page, ana, "Family");
  await makePages(page);
  await page.reload();
  await expect(tree(page)).toBeVisible();

  await openSwitcher(page);
  // Two letters swapped, accents left out and a sharp s spelt out: the server's matcher, compiled.
  await page.keyboard.type("bugdet pl");
  // A word that was taken for another makes the title a guess: it is listed as a similar title,
  // once the server has said that no page has all that was typed.
  const similar = group(page, "Similar titles").getByRole("option");
  await expect(similar.first()).toHaveText(/^Budget plan/);
  await expect(similar.first().locator("mark")).toHaveText(["Budget", "plan"]);
  // Letters without their accents and a sharp s spelt out are the same words, and no guess.
  const found = group(page, "Pages").getByRole("option");
  await page.keyboard.press("Control+a");
  await page.keyboard.type("creme brulee");
  await expect(found.first()).toHaveText(/^Crème brûlée/);
  await page.keyboard.press("Control+a");
  await page.keyboard.type("strasse");
  await expect(found.first()).toHaveText(/^Übersicht Straße/);

  // The worker and the compiled matcher came from this server, under its policy, and ran.
  expect(loaded.length).toBeGreaterThanOrEqual(2);
  for (const answer of loaded)
    expect(answer).toMatch(/^200 .*script-src 'self' 'wasm-unsafe-eval'/);
  expect(refused).toEqual([]);

  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/w\/family\/p\/.*[0-9a-f]{32}$/);
  await expect(box(page)).toBeHidden();
});

test("opening it asks the server nothing, and it lists where she was", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  // Two pages opened one after the other, from the tree.
  for (const title of ["Apple pie", "Budget 2026"]) {
    await row(page, title).click();
    await expect(page).toHaveURL(/\/p\//);
    await expect(tree(page).locator('[aria-current="page"]')).toHaveAccessibleName(title);
  }
  await page.waitForLoadState("networkidle");
  const sent = requests(page);
  await openSwitcher(page);
  const recent = group(page, "Recent").getByRole("option");
  // The page on screen is left out: the first row is the one before it.
  await expect(recent.first()).toHaveText(/^Apple pie/);
  expect(sent).toEqual([]);
  await page.keyboard.type("budget");
  await expect(group(page, "Pages").getByRole("option")).toHaveCount(2);
  // Titles are found without the server. Only the text of pages is asked of it.
  expect(sent.filter((request) => !request.endsWith("/search"))).toEqual([]);

  await page.keyboard.press("Escape");
  await expect(box(page)).toHaveValue("");
  await page.keyboard.press("Enter");
  await expect(tree(page).locator('[aria-current="page"]')).toHaveAccessibleName("Apple pie");
});

test("a text that finds nothing keeps the last rows, and then says so", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  // The server finds nothing in the text of pages either: nothing found means that both looked.
  await answer(page, () => []);
  await openSwitcher(page);
  await page.keyboard.type("apple");
  const option = group(page, "Pages").getByRole("option");
  await expect(option).toHaveCount(1);
  await page.keyboard.type("qqq");
  await expect(line(page, "Nothing found for “appleqqq”.")).toBeVisible();
  // What is left is the offer to make that page.
  await expect(page.getByRole("option")).toHaveText(["New page “appleqqq” in Private"]);
  await page.keyboard.press("Control+a");
  await page.keyboard.type(">");
  await expect(group(page, "Actions").getByRole("option")).toHaveText([
    "New page in Private",
    "Home",
    "Settings",
    "Invite people",
    "Trash",
    "Your account",
    /theme$/,
    "Sign out",
  ]);
});

test("a text and Enter in one burst open the page that was typed", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  // Twelve times, as fast as the browser takes keys, and each time the other of two pages: the
  // first row before anything is typed is always the page of the round before.
  for (let round = 0; round < 12; round += 1) {
    const [typed, title] =
      round % 2 === 0 ? ["zebra cros", "Zebra crossing"] : ["yak", "Yak shaving"];
    await page.keyboard.press("Control+k");
    await page.keyboard.type(typed);
    await page.keyboard.press("Enter");
    await expect(tree(page).locator('[aria-current="page"]')).toHaveAccessibleName(title);
    await page.goBack();
    await expect(page).toHaveURL(/\/w\/family$/);
  }
});

test("it can be used with a screen reader, in both themes, and fits a narrow screen", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await answer(page, () => []);
  await openSwitcher(page);
  await page.keyboard.type("budget");
  await expect(group(page, "Pages").getByRole("option")).toHaveCount(2);
  await expect(page.getByRole("status")).toHaveText("2 pages");
  await expectAccessible(page);

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(group(page, "Pages").getByRole("option")).toHaveCount(2);
  await expectFits(page);
  const size = await page.getByRole("dialog", { name: "Find a page" }).boundingBox();
  expect(size).toMatchObject({ x: 0, y: 0, width: 390, height: 844 });
});

test("a favourite is in the sidebar and in the switcher, and she moves it", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const workspace_id = await workspaceId(page, "family");
  // Two pages she has not opened: one that is among the recent pages is listed there instead.
  const ids = await makeFavourites(page, workspace_id, ["Crème brûlée", "Budget plan"]);
  expect(ids).toHaveLength(2);
  const kept = page.getByRole("navigation", { name: "Workspace" }).getByRole("region", {
    name: "Favourites",
  });
  // The server tells the open page, which has asked for nothing.
  await expect(kept.getByRole("link")).toHaveText(["Crème brûlée", "Budget plan"]);
  await kept.getByRole("link", { name: "Budget plan" }).focus();
  await page.keyboard.press("Alt+ArrowUp");
  await expect(kept.getByRole("link")).toHaveText(["Budget plan", "Crème brûlée"]);
  await page.reload();
  await expect(kept.getByRole("link")).toHaveText(["Budget plan", "Crème brûlée"]);

  await openSwitcher(page);
  await expect(group(page, "Favourites").getByRole("option")).toHaveText([
    /^Budget plan/,
    /^Crème brûlée/,
  ]);
});

/** Marks the pages with these titles as favourites, through the API. */
async function makeFavourites(page: Page, workspace_id: string, wanted: string[]) {
  const all = await call(page, "GET /api/workspaces/{workspace_id}/tree", {
    path: { workspace_id },
    query: {},
  });
  const pages: unknown[] = Array.isArray(readList(all.body)) ? readList(all.body) : [];
  const ids = wanted.map((title) =>
    read(
      pages.find((one) => read(one, "title") === title),
      "id",
    ),
  );
  for (const page_id of ids) {
    const { status } = await call(
      page,
      "PUT /api/workspaces/{workspace_id}/pages/{page_id}/favorite",
      { path: { workspace_id, page_id }, body: { order: { to: "last" } } },
    );
    expect(status).toBe(204);
  }
  return ids;
}

function readList(body: unknown): unknown[] {
  const pages: unknown =
    typeof body === "object" && body !== null && "pages" in body ? body.pages : [];
  return Array.isArray(pages) ? pages : [];
}

test("the next visit starts from this browser's copy, also without the server", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  // The copy is written a moment after the last change.
  await expect
    .poll(() => page.evaluate("localStorage.getItem('zettel:cache')"), { timeout: 15_000 })
    .toBe("family");
  // The tree is large and written by itself, when it has not changed for a while.
  await expect
    .poll(() => savedKeys(page), { timeout: 20_000 })
    .toContainEqual(expect.stringMatching(/:family:tree$/));
  await page.route("**/api/**", (route) => route.abort());
  await page.reload();
  await expect(row(page, "Apple pie")).toBeVisible();
  await openSwitcher(page);
  await page.keyboard.type("pie");
  // A list, which is waited for: after the first letter there are more pages than this one.
  await expect(group(page, "Pages").getByRole("option")).toHaveText([/^Apple pie/]);
  await page.unroute("**/api/**");
});

test("signing out leaves no title on this browser's disk", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await expect
    .poll(() => page.evaluate("localStorage.getItem('zettel:cache')"), { timeout: 15_000 })
    .toBe("family");
  await page.getByRole("button", { name: "Account: Ana" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login/);
  const left = await savedKeys(page);
  expect(left).toEqual([]);
  // The note that the server is owed the news goes as soon as it has answered.
  await expect
    .poll(() =>
      page.evaluate("Object.keys(localStorage).filter((key) => key.startsWith('zettel:'))"),
    )
    .toEqual(["zettel:signed-out"]);
});

test("a sign-out that the server does not hear of still signs her out here, and is made up for", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await page.route("**/api/auth/logout", (route) => route.abort());
  await page.getByRole("button", { name: "Account: Ana" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login/);
  await expect(page.getByText("You are signed out in this browser")).toBeVisible();
  // The cookie is still there, and the server would take it: the app does not ask.
  await page.goto("/w/family");
  await expect(page).toHaveURL(/\/login/);
  expect(await page.evaluate("localStorage.getItem('zettel:sign-out-owed')")).toBe("yes");

  // The server can be reached again: the next page tells it first.
  await page.unroute("**/api/auth/logout");
  await page.goto("/w/family");
  await expect(page).toHaveURL(/\/login/);
  await expect.poll(() => page.evaluate("localStorage.getItem('zettel:sign-out-owed')")).toBeNull();
  await expect(page.getByText("You are signed out in this browser")).toBeHidden();
});
