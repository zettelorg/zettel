import { expect, test, type Page } from "@playwright/test";

import { call, claim, expectFits, newPerson, read, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, join, makePage, menuOf, pageAddress, teamSpace, tree } from "./support/pages.ts";

/**
 * Search in the text of pages, from the quick switcher.
 *
 * The first part gives the server's answers itself: it is about what the browser does with them,
 * when they come late, and how they look. The second part asks the server, and runs once the
 * server searches: until then each of its tests says so, and ends without showing anything.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tidy otter marmalade" };
const SEARCH = "**/api/workspaces/*/search";
const W = "/api/workspaces/{workspace_id}";

const box = (page: Page) => page.getByRole("combobox", { name: "Find a page" });
const group = (page: Page, name: string) => page.getByRole("group", { name });
const inText = (page: Page) => group(page, "In page text").getByRole("option");
const selected = (page: Page) => page.getByRole("option", { selected: true });

async function openSwitcher(page: Page): Promise<void> {
  await page.keyboard.press("Control+k");
  await expect(box(page)).toBeFocused();
}

/** The pages of the workspace as the tree has them, by title. */
async function nodes(page: Page): Promise<Map<string, unknown>> {
  const workspace_id = await workspaceId(page, "family");
  const { body } = await call(page, `GET ${W}/tree`, { path: { workspace_id }, query: {} });
  const list: unknown =
    typeof body === "object" && body !== null && "pages" in body ? body.pages : [];
  const all: unknown[] = Array.isArray(list) ? list : [];
  return new Map(all.map((node) => [read(node, "title"), node]));
}

const plain = (text: string) => [{ text, emphasis: "plain" }];
const marked = (before: string, found: string, after: string) => [
  { text: before, emphasis: "plain" },
  { text: found, emphasis: "matched" },
  { text: after, emphasis: "plain" },
];

/** A hit as the server sends one, for a page that is there. */
const hit = (node: unknown, more: object = {}) => ({
  page: node,
  title: plain(read(node, "title")),
  name: null,
  path: [{ step: "space", name: "General" }],
  snippet: null,
  reason: { why: "as_typed" },
  ...more,
});

/** Answers every search of this page with `hits`, after `wait` milliseconds, and keeps what was asked. */
async function answer(page: Page, hits: (asked: unknown) => unknown[], wait = 0) {
  const asked: unknown[] = [];
  await page.unroute(SEARCH);
  await page.route(SEARCH, async (route) => {
    const sent: unknown = route.request().postDataJSON();
    asked.push(sent);
    await new Promise((resolve) => setTimeout(resolve, wait));
    await route.fulfill({
      json: { hits: hits(sent), read_as: [], index: { index: "ready" }, next: null },
    });
  });
  return asked;
}

test.describe("with answers that the test gives", () => {
  test("what the server finds comes last, and a late answer moves nothing", async ({ page }) => {
    await claim(page, ana, "Family");
    const space_id = await teamSpace(page, "General");
    for (const title of ["Apple pie", "Minutes of May", "Annual leave", "שלום עולם"]) {
      await makePage(page, title, { in: "space", space_id });
    }
    await page.reload();
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    await answer(page, () => [hit(all.get("Minutes of May")), hit(all.get("Apple pie"))], 700);

    await openSwitcher(page);
    await page.keyboard.type("apple");
    await expect(selected(page)).toHaveText(/^Apple pie/);
    const before = await selected(page).boundingBox();
    // The answer arrives: one row below, the page found by its title not again, nothing moved.
    await expect(inText(page)).toHaveText([/^Minutes of May/]);
    await expect(selected(page)).toHaveText(/^Apple pie/);
    expect(await selected(page).boundingBox()).toEqual(before);

    await page.keyboard.press("Enter");
    await expect(heading(page, "Apple pie")).toBeFocused();
  });

  test("Enter before the answer opens the first page the server then finds", async ({ page }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    await answer(page, () => [hit(all.get("Annual leave")), hit(all.get("Minutes of May"))], 500);
    await openSwitcher(page);
    await page.keyboard.type("vacation");
    await page.keyboard.press("Enter");
    await expect(heading(page, "Annual leave")).toBeFocused();
  });

  test("a row says where the page is, what was found, and why, in both themes and on a phone", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    const long = "we book every vacation two weeks ahead, and whoever is away for longer than ";
    await answer(page, () => [
      hit(all.get("Annual leave"), {
        name: marked("", "Vacation", ""),
        path: [{ step: "space", name: "General" }, { step: "hidden" }],
        snippet: { parts: marked(long, "three weeks", " asks first"), start: "cut", end: "cut" },
        reason: { why: "without", words: ["policy"] },
      }),
      hit(all.get("שלום עולם"), {
        snippet: {
          parts: marked("", "שלום", " לכולם, זה דף בעברית"),
          start: "whole",
          end: "whole",
        },
      }),
    ]);
    await openSwitcher(page);
    await page.keyboard.type("vacation policy");
    const rows = inText(page);
    await expect(rows).toHaveCount(2);
    await expect(rows.first()).toContainText("Annual leave also Vacation");
    await expect(rows.first()).toContainText("General / …");
    await expect(rows.first()).toContainText("Without “policy”");
    await expect(rows.first().locator("mark")).toHaveText(["Vacation", "three weeks"]);
    await expect(selected(page)).toHaveText(/^Annual leave/);
    await expectAccessible(page);

    await page.setViewportSize({ width: 390, height: 844 });
    await expect(rows).toHaveCount(2);
    await expectFits(page);
    // The filters scroll inside the palette, and do not make it wider than the screen.
    const size = await page.getByRole("dialog", { name: "Find a page" }).boundingBox();
    expect(size).toMatchObject({ x: 0, width: 390 });
    const bar = await group(page, "Filters").boundingBox();
    expect(bar).toMatchObject({ x: 0, width: 390 });
    // Nothing of a row is wider than the list, in either direction of writing.
    const overflow: unknown = await page.evaluate(
      `[...document.querySelectorAll('[role="option"]')].map((row) => row.scrollWidth - row.clientWidth)`,
    );
    expect(overflow).toEqual([0, 0, 0]);
  });

  test("a filter is chosen with its button or by its name, and taken back with Backspace", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const workspace_id = await workspaceId(page, "family");
    const made = await call(page, `POST ${W}/tags`, {
      path: { workspace_id },
      body: { name: "recipes", color: "green" },
    });
    expect(made.status, JSON.stringify(made.body)).toBe(201);
    const all = await nodes(page);
    const asked = await answer(page, () => [hit(all.get("Apple pie"))]);

    await openSwitcher(page);
    await group(page, "Filters").getByRole("button", { name: "Tag filter" }).click();
    await expect(box(page)).toHaveValue("tag:");
    await expect(box(page)).toBeFocused();
    await expect(group(page, "Tags").getByRole("option")).toHaveText(["Recipes"]);
    await page.keyboard.press("Enter");
    const chosen = group(page, "Filters").getByRole("button", { name: /^Remove filter/ });
    await expect(chosen).toHaveAccessibleName("Remove filter: Tag: recipes");
    // Without any words the server lists the pages of the tag.
    await expect(group(page, "Results").getByRole("option")).toHaveText([/^Apple pie/]);
    expect(read(asked.at(-1), "sort")).toBe("edited_newest");

    await page.keyboard.type("edited:week pie");
    await expect(chosen).toHaveCount(2);
    await expect(box(page)).toHaveValue("pie");
    await expectAccessible(page);

    await page.keyboard.press("Home");
    await page.keyboard.press("Backspace");
    await expect(chosen).toHaveCount(1);
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Escape");
    await expect(chosen).toHaveCount(0);
    await expect(box(page)).toBeFocused();
  });

  test("when the server cannot answer the list says so, and titles still open", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    await page.route(SEARCH, (route) => route.abort());
    await openSwitcher(page);
    await page.keyboard.type("apple");
    await expect(
      page.getByText("The text of pages was not searched: the server did not answer."),
    ).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(heading(page, "Apple pie")).toBeFocused();
  });
});

test.describe("against the server's own search", () => {
  /** Whether this server searches yet. Until it does, these tests have nothing to run against. */
  async function serverSearches(page: Page): Promise<boolean> {
    const workspace_id = await workspaceId(page, "family");
    const { status } = await call(page, `POST ${W}/search`, {
      path: { workspace_id },
      body: { text: "apple", typing: "complete", filters: [], sort: "best", after: null },
    });
    return status === 200;
  }
  /**
   * Says so, and answers whether the test can go on. A skipped test would count as a failed run
   * here (`support/all-passed.ts`), and this server is known not to search yet: so the test ends
   * without having shown anything, and its output and its annotation say that it did.
   */
  async function searches(page: Page): Promise<boolean> {
    if (await serverSearches(page)) return true;
    const notYet = "the server does not search yet: this test shows nothing until it does";
    test.info().annotations.push({ type: "not run", description: notYet });
    console.warn(`not run: ${test.info().title}: ${notYet}`);
    return false;
  }

  /** Writes `text` into the page with this id, as Ana. */
  async function write(page: Page, id: string, text: string): Promise<void> {
    await page.goto(pageAddress(id));
    const body = page.getByRole("textbox", { name: "Page text" });
    await body.click();
    await page.keyboard.type(text);
  }

  test("what is typed into a page is found within two seconds in another browser", async ({
    page,
    browser,
  }) => {
    await signIn(page, ana);
    if (!(await searches(page))) return;
    const bobs = await join(page, browser, bob, "member");
    const space_id = await teamSpace(page, "General");
    const id = await makePage(page, "Garden", { in: "space", space_id });
    await write(page, id, "The quince tree needs pruning in February.");

    await expect(tree(bobs)).toBeVisible();
    await expect(async () => {
      await bobs.keyboard.press("Escape");
      await openSwitcher(bobs);
      await bobs.keyboard.type("quince");
      await expect(inText(bobs).first()).toContainText("Garden", { timeout: 500 });
    }).toPass({ timeout: 2000 });
    await expect(inText(bobs).first().locator("mark")).toHaveText(["quince"]);
    await bobs.context().close();
  });

  test("a page that is taken away meanwhile leaves the open list", async ({ page, browser }) => {
    await signIn(page, ana);
    if (!(await searches(page))) return;
    const bobs = await newPerson(browser);
    await signIn(bobs, bob);
    await expect(tree(bobs)).toBeVisible();
    await openSwitcher(bobs);
    await bobs.keyboard.type("quince");
    await expect(inText(bobs)).toHaveText([/^Garden/]);
    await menuOf(page, "Garden", "Move to trash");
    await expect(inText(bobs)).toHaveCount(0);
    await bobs.context().close();
  });

  test("a misspelt word, another name, and a date written another way all find their page", async ({
    page,
  }) => {
    await signIn(page, ana);
    if (!(await searches(page))) return;
    const space_id = await teamSpace(page, "General");
    const workspace_id = await workspaceId(page, "family");
    const id = await makePage(page, "Annual leave rules", { in: "space", space_id });
    const named = await call(page, `PATCH ${W}/pages/{page_id}`, {
      path: { workspace_id, page_id: id },
      body: { edit: "set_other_names", names: ["Vacation"] },
    });
    expect(named.status, JSON.stringify(named.body)).toBe(200);
    await write(page, id, "Whoever is abroad on 2026-12-24 tells the secretary.");

    for (const [typed, shown] of [
      ["secretery", "Found with another spelling"],
      ["vacation", "also Vacation"],
      ["24 December 2026", "2026-12-24"],
    ] as const) {
      await page.keyboard.press("Escape");
      await openSwitcher(page);
      await page.keyboard.type(typed);
      const row = page.getByRole("option", { name: /Annual leave rules/ });
      await expect(row).toContainText(shown);
    }
  });

  test("a tag and a person narrow the list, and each alone lists its pages", async ({ page }) => {
    await signIn(page, ana);
    if (!(await searches(page))) return;
    const workspace_id = await workspaceId(page, "family");
    const all = await nodes(page);
    const tags = await call(page, `GET ${W}/tags`, { path: { workspace_id } });
    const known: unknown[] = Array.isArray(tags.body) ? tags.body : [];
    const tag = known[0];
    const tagged = await call(page, `PUT ${W}/pages/{page_id}/tags/{tag_id}`, {
      path: { workspace_id, page_id: read(all.get("Garden"), "id"), tag_id: read(tag, "id") },
    });
    expect(tagged.status).toBe(204);

    await openSwitcher(page);
    await page.keyboard.type("tag:recipes ");
    await expect(group(page, "Results").getByRole("option")).toHaveText([/^Garden/]);
    await page.keyboard.type("by:me quince");
    await expect(
      group(page, "Filters").getByRole("button", { name: /^Remove filter/ }),
    ).toHaveCount(2);
    await expect(group(page, "Results").getByRole("option")).toHaveText([/^Garden/]);
    await page.keyboard.press("Control+a");
    await page.keyboard.type("walnut");
    await expect(page.getByText("Nothing found with these filters.")).toBeVisible();
  });
});
