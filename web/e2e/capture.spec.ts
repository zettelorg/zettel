import { expect, test, type Page } from "@playwright/test";

import {
  at,
  call,
  claim,
  fillSignIn,
  itemsIn,
  newPerson,
  read,
  signIn,
  workspaceId,
} from "./support/app.ts";
import { crumbs, join, ownSpace, pageIdOf, row, statusOf, titleField } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const gus = { name: "Gus", email: "gus@example.org", password: "a guest of the family 7" };

const W = "/api/workspaces/{workspace_id}";
/** The requests that read the text of a page and set it. */
const TEXT = "**/api/workspaces/*/pages/*/body";

const title = (page: Page) => page.getByRole("textbox", { name: "Title", exact: true });
const note = (page: Page) => page.getByRole("textbox", { name: "Note", exact: true });
const saved = (page: Page) => page.getByRole("status").filter({ hasText: "Saved" });
const switcher = (page: Page) => page.getByRole("combobox", { name: "Workspace" });
/** The workspace that the list shows as the one chosen. */
const chosen = (page: Page) => switcher(page).locator("option:checked");
const save = (page: Page) => page.getByRole("button", { name: "Save", exact: true });

/** Opens the screen, which begins with the cursor in the text. */
async function open(page: Page): Promise<void> {
  await page.goto("/capture");
  await expect(page.getByRole("heading", { level: 1, name: "Quick capture" })).toBeVisible();
  await expect(note(page)).toBeFocused();
}

/** Every request that makes a page or sets its text from now on, as `METHOD /path`. */
function writes(page: Page): string[] {
  const sent: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (request.method() !== "GET" && pathname.includes("/pages")) {
      sent.push(`${request.method()} ${pathname}`);
    }
  });
  return sent;
}

/** The kinds of the blocks of a page, in their order, as the server has them. */
async function kindsOf(page: Page, slug: string, page_id: string): Promise<string[]> {
  const { body } = await call(page, `GET ${W}/pages/{page_id}/body`, {
    path: { workspace_id: await workspaceId(page, slug), page_id },
  });
  const blocks = at(body, "blocks");
  return (Array.isArray(blocks) ? blocks : []).map((block) => read(block, "content", "type"));
}

/** An id as the API takes it, from the 32 digits that an address ends with. */
const asId = (hex: string) => hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");

/** The id of the space that a page is in. */
async function spaceOf(page: Page, slug: string, page_id: string): Promise<string> {
  const { body } = await call(page, `GET ${W}/pages/{page_id}`, {
    path: { workspace_id: await workspaceId(page, slug), page_id },
  });
  return read(body, "in_space_id");
}

test("Ana writes a note with the keyboard alone, and it is a page in her private space that nobody else can open", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const bobs = await join(page, browser, bob, "member");
  await open(page);
  await expect(page).toHaveTitle("Quick capture · Zettel");
  // One workspace: there is nothing to choose.
  await expect(switcher(page)).toHaveCount(0);

  await page.keyboard.type("Milk and bread\n\n# not a heading\n- nor a list");
  await page.keyboard.press("Control+Enter");
  await expect(saved(page)).toHaveText("Saved “Milk and bread”. Open it");
  // Ready for the next one.
  await expect(note(page)).toHaveValue("");
  await expect(note(page)).toBeFocused();

  await page.getByRole("link", { name: "Open it" }).click();
  await expect(page).toHaveURL(/\/w\/family\/p\/milk-and-bread-[0-9a-f]{32}$/);
  await expect(titleField(page)).toHaveValue("Milk and bread");
  await expect(crumbs(page)).toContainText("Private");
  // The lines are the text as it was typed: nothing in it was read as Markdown.
  await expect(page.getByText("# not a heading", { exact: true })).toBeVisible();
  await expect(page.getByText("- nor a list", { exact: true })).toBeVisible();

  const id = pageIdOf(page);
  expect(await kindsOf(page, "family", id)).toEqual(["paragraph", "paragraph", "paragraph"]);
  expect(await spaceOf(page, "family", id)).toBe(await ownSpace(page));
  // Bob is a member of the same workspace, and it is not his.
  expect(await statusOf(bobs, id)).toBe(404);
  expect(await statusOf(page, id)).toBe(200);
  await bobs.context().close();
});

test("a note survives a reload and a request that fails, and is one page in the end", async ({
  page,
}) => {
  await signIn(page, ana);
  await open(page);
  await title(page).fill("Ideas");
  await title(page).press("Enter");
  await expect(note(page)).toBeFocused();
  await page.keyboard.type("A lamp for the hall");
  await page.reload();
  await expect(title(page)).toHaveValue("Ideas");
  await expect(note(page)).toHaveValue("A lamp for the hall");

  // The page is made, and the request with its text never arrives.
  await page.route(TEXT, (route) => route.abort());
  await save(page).click();
  await expect(page.getByRole("alert")).toHaveText(
    "The page was made, but its text may not be in it yet. Save again to put it there.",
  );
  await expect(saved(page)).toHaveCount(0);
  await expect(title(page)).toBeDisabled();

  // Also after a reload the text goes into that page, and no second one is made.
  await page.unroute(TEXT);
  await page.reload();
  await expect(note(page)).toHaveValue("A lamp for the hall");
  await expect(title(page)).toBeDisabled();
  await expect(page.getByRole("alert")).toHaveText(
    "The page was made, but its text may not be in it yet. Save again to put it there.",
  );
  const sent = writes(page);
  await note(page).press("Control+Enter");
  await expect(saved(page)).toHaveText("Saved “Ideas”. Open it");
  expect(sent.filter((request) => request.startsWith("POST"))).toEqual([]);
  await expect(title(page)).toHaveValue("");
  await expect(title(page)).toBeEnabled();

  await page.getByRole("link", { name: "Open it" }).click();
  await expect(page.getByText("A lamp for the hall", { exact: true })).toBeVisible();
  await expect(row(page, "Ideas")).toHaveCount(1);
});

test("a note whose text arrived, though no answer came, is not put there a second time", async ({
  page,
}) => {
  await signIn(page, ana);
  await open(page);
  await page.keyboard.type("Feed the cat\nAnd the fish");
  // The server takes the text, and its answer is lost on the way back.
  await page.route(TEXT, async (route) => {
    // The page is read before anything is written there, and that has its answer.
    if (route.request().method() === "GET") return route.continue();
    await route.fetch();
    await route.abort();
  });
  await page.keyboard.press("Control+Enter");
  await expect(page.getByRole("alert")).toHaveText(
    "The page was made, but its text may not be in it yet. Save again to put it there.",
  );

  await page.unroute(TEXT);
  const sent = writes(page);
  await save(page).click();
  await expect(saved(page)).toHaveText("Saved “Feed the cat”. Open it");
  // It was read, and it was the note: nothing was written again.
  expect(sent).toEqual([]);
  await page.getByRole("link", { name: "Open it" }).click();
  await expect(page.getByText("And the fish", { exact: true })).toHaveCount(1);
  expect(await kindsOf(page, "family", pageIdOf(page))).toEqual(["paragraph", "paragraph"]);
});

test("Escape leaves for the app, and what was typed is there on the way back", async ({ page }) => {
  await signIn(page, ana);
  await open(page);
  await page.keyboard.type("Half a thought");
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/w\/family/);
  await open(page);
  await expect(note(page)).toHaveValue("Half a thought");
});

test("in several workspaces a note goes to the one that was used last, or to the one that is chosen", async ({
  page,
}) => {
  await signIn(page, ana);
  const made = await call(page, "POST /api/workspaces", { body: { name: "Work", slug: "work" } });
  expect(made.status, JSON.stringify(made.body)).toBe(201);
  await page.goto("/w/work");
  await expect(page.getByRole("tree", { name: "Pages" })).toBeVisible();

  await open(page);
  await expect(chosen(page)).toHaveText("Work");
  await page.keyboard.type("Ask about the invoice");
  await page.keyboard.press("Control+Enter");
  await expect(saved(page)).toContainText("Saved “Ask about the invoice”.");
  const inWork = page.getByRole("link", { name: "Open it" });
  await expect(inWork).toHaveAttribute(
    "href",
    /^\/w\/work\/p\/ask-about-the-invoice-[0-9a-f]{32}$/,
  );
  const workId = asId((await inWork.getAttribute("href"))?.slice(-32) ?? "");
  const spaces = await call(page, `GET ${W}/spaces`, {
    path: { workspace_id: await workspaceId(page, "work") },
  });
  const all = itemsIn(spaces.body);
  const own = all.find((space) => read(at(space, "kind"), "kind") === "private");
  expect(await spaceOf(page, "work", workId)).toBe(read(own, "id"));

  await switcher(page).selectOption({ label: "Family" });
  await expect(chosen(page)).toHaveText("Family");
  await note(page).fill("Water the plants");
  await note(page).press("Control+Enter");
  await expect(saved(page)).toContainText("Saved “Water the plants”.");
  await expect(page.getByRole("link", { name: "Open it" })).toHaveAttribute(
    "href",
    /^\/w\/family\/p\//,
  );

  // The choice is kept, whichever workspace the app showed last.
  await page.reload();
  await expect(chosen(page)).toHaveText("Family");
});

test("a guest is told that they have no private space, and makes no page", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const guests = await join(page, browser, gus, "guest");
  const sent = writes(guests);
  await open(guests);
  await expect(
    guests.getByText(
      "You are a guest in Family, and a guest has no private space. An admin of Family can make you a member.",
    ),
  ).toBeVisible();
  await expect(guests.getByRole("alert")).toHaveCount(0);
  await expect(save(guests)).toBeDisabled();
  await guests.keyboard.type("For myself");
  await guests.keyboard.press("Control+Enter");
  await expect(note(guests)).toHaveValue("For myself");
  await expect(saved(guests)).toHaveCount(0);
  expect(sent).toEqual([]);
  await guests.context().close();
});

test("whoever is signed out signs in first, and comes to the note", async ({ browser }) => {
  const page = await newPerson(browser);
  await page.goto("/capture");
  await expect(page).toHaveURL(/\/login\?next=%2Fcapture$/);
  await fillSignIn(page, ana);
  await expect(page).toHaveURL(/\/capture$/);
  await expect(note(page)).toBeFocused();
  await page.context().close();
});
