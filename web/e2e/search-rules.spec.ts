import { expect, test, type Route } from "@playwright/test";

import type { ChangePage } from "../src/api/types.ts";
import { at, call, claim, read, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, makePage, row, teamSpace, tree } from "./support/pages.ts";
import {
  answer,
  askedFor,
  box,
  door,
  found,
  group,
  hit,
  pagesFound,
  line,
  nodes,
  openSwitcher,
  SEARCH,
  selected,
} from "./support/search.ts";

/**
 * The two rules of the quick switcher where search could break them: the selection moves by a
 * key, the pointer or the loss of its row, and Enter waits for everything that belongs to what
 * was typed. And what else a page is called, which the server keeps.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

test("the pages and the tag of this file", async ({ page }) => {
  await claim(page, ana, "Family");
  const space_id = await teamSpace(page, "General");
  for (const title of ["Apple pie", "Minutes of May", "Annual leave"]) {
    await makePage(page, title, { in: "space", space_id });
  }
  const made = await call(page, "POST /api/workspaces/{workspace_id}/tags", {
    path: { workspace_id: await workspaceId(page, "family") },
    body: { name: "recipes", color: "green" },
  });
  expect(made.status, JSON.stringify(made.body)).toBe(201);
});

/** Twenty pages that only the test's server knows, made of one that is there. */
const hits = (node: unknown, from: number) =>
  Array.from({ length: 20 }, (_, at) => {
    const number = String(from + at).padStart(2, "0");
    const id = `01900000-0000-7000-8000-0000000000${number}`;
    const title = `Hit ${number}`;
    return hit(node, { id, title, title_parts: [{ text: title, emphasis: "plain" }] });
  });

/** Whether a search asks for the first part of its answer. */
const isFirst = (sent: unknown) => askedFor(sent, "after") === undefined;

/** Whether a search was sent with a tag to narrow it. */
function isFiltered(sent: unknown): boolean {
  const tags = askedFor(sent, "tag_ids");
  return Array.isArray(tags) && tags.length > 0;
}

/** The other names that a change gives a page, and none if it is about something else. */
function namesIn(sent: unknown): unknown[] {
  const names = at(sent, "other_names" satisfies keyof ChangePage);
  return Array.isArray(names) ? names : [];
}

/** The first part of an answer of forty pages, or the second, which comes when the test lets it. */
async function inTwoParts(route: Route, node: unknown, second: Promise<void>): Promise<void> {
  const first = isFirst(route.request().postDataJSON());
  if (!first) await second;
  const next = first ? "more" : null;
  await route.fulfill({ json: found(hits(node, first ? 10 : 30), next) });
}

test("“More results” keeps the selection in its place, and then selects the first new page", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const node = (await nodes(page)).get("Apple pie");
  const second = door();
  await page.route(SEARCH, (route) => inTwoParts(route, node, second.opened));
  await openSwitcher(page);
  await page.keyboard.type("hit");
  await expect(pagesFound(page)).toHaveCount(21);
  await expect(selected(page)).toHaveText(/^Hit 10/);
  for (let step = 0; step < 20; step += 1) await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText("More results");
  // Run in the page, as text: how far the list is scrolled.
  const scrolledTo = async () =>
    Number(
      await page.evaluate(
        `document.querySelector('[role="listbox"]')?.parentElement?.scrollTop ?? NaN`,
      ),
    );
  const scrolled = await scrolledTo();
  expect(scrolled).toBeGreaterThan(0);

  await page.keyboard.press("Enter");
  // While the part is on its way: the same row, the same place, and Enter opens nothing.
  await expect(selected(page)).toHaveText("Looking for more…");
  expect(await scrolledTo()).toBe(scrolled);
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/w\/family$/);
  second.open();
  // The part is there: its first page is selected, where the row was.
  await expect(pagesFound(page)).toHaveCount(40);
  await expect(selected(page)).toHaveText(/^Hit 30/);
  expect(await scrolledTo()).toBeGreaterThanOrEqual(scrolled);
  await expect(page).toHaveURL(/\/w\/family$/);
});

test("Enter waits for the tags that a written filter names, and never searches it as words", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const all = await nodes(page);
  const asked = await answer(page, (sent) => [
    hit(all.get(isFiltered(sent) ? "Annual leave" : "Minutes of May")),
  ]);
  // The tags come when the test lets them.
  const tags = door();
  await page.route("**/api/workspaces/*/tags*", async (route) => {
    await tags.opened;
    await route.continue();
  });
  await openSwitcher(page);
  await page.keyboard.type("tag:recipes zebra");
  await page.keyboard.press("Enter");
  await expect(line(page, "Loading the tags…")).toBeVisible();
  expect(asked).toEqual([]);
  tags.open();
  // The page that the search with the filter finds, and not the one that the words alone would.
  await expect(heading(page, "Annual leave")).toBeFocused();
  expect(asked.map((sent) => read(sent, "text"))).toEqual(["zebra"]);
});

test("Escape takes one thing back at a time, and a filter leaves the caret where it was written", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await answer(page, () => []);
  await openSwitcher(page);
  await page.keyboard.type("garden plan");
  for (let step = 0; step < 4; step += 1) await page.keyboard.press("ArrowLeft");
  await page.keyboard.type("tag:recipes big ");
  await expect(box(page)).toHaveValue("garden big plan");
  const chosen = group(page, "Filters").getByRole("button", { name: /^Remove filter/ });
  await expect(chosen).toHaveCount(1);

  await group(page, "Filters").getByRole("button", { name: "Made by filter" }).click();
  await expect(box(page)).toHaveValue("garden big plan by:");
  await page.keyboard.press("Escape");
  await expect(box(page)).toHaveValue("garden big plan ");
  await expect(chosen).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(box(page)).toHaveValue("");
  await expect(chosen).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(chosen).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(box(page)).toBeHidden();
});

test("a filter is picked from the list in front of a word, and an unknown one opens nothing", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const all = await nodes(page);
  const asked = await answer(page, () => [hit(all.get("Minutes of May"))]);
  await openSwitcher(page);
  await page.keyboard.type("garden plan");
  for (let step = 0; step < 4; step += 1) await page.keyboard.press("ArrowLeft");
  // Typed right in front of "plan": its value ends at the caret, and the list offers the tag.
  await page.keyboard.type("tag:rec");
  await expect(box(page)).toHaveValue("garden tag:recplan");
  await expect(group(page, "Tags").getByRole("option")).toHaveText(["recipes"]);
  await page.keyboard.press("Enter");
  await expect(box(page)).toHaveValue("garden plan");
  const chosen = group(page, "Filters").getByRole("button", { name: /^Remove filter/ });
  await expect(chosen).toHaveAccessibleName("Remove filter: Tag: recipes");

  // A tag that nobody has: Enter in one go opens no page, and the line says why.
  await page.keyboard.press("Control+a");
  await page.keyboard.type("tag:nothing minutes");
  await page.keyboard.press("Enter");
  await expect(
    line(page, "No tag called “nothing”, so “tag:nothing” is searched as words."),
  ).toBeVisible();
  await expect(page.getByRole("option", { name: /Minutes of May/ })).toBeVisible();
  await expect(page).toHaveURL(/\/w\/family$/);
  expect(asked.map((sent) => read(sent, "text")).at(-1)).toBe("tag:nothing minutes");
});

test("names taken away one after the other on a slow line all stay away", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await row(page, "Minutes of May").click();
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: "Other names…" }).click();
  const dialog = page.getByRole("dialog", { name: "What else “Minutes of May” is called" });
  const field = dialog.getByRole("textbox", { name: "Other names" });
  for (const name of ["One", "Two", "Three", "Four"]) {
    await field.fill(name);
    await field.press("Enter");
  }
  await expect(dialog.getByRole("listitem")).toHaveText(["One", "Two", "Three", "Four"]);
  // Neither removal is answered from now on, until the test lets it. A name that is still being added is sent
  // with "One" in its new list, and is neither held nor counted.
  const answers = door();
  let answered = 0;
  await page.route("**/api/workspaces/*/pages/*", async (route) => {
    const sent = route.request();
    const isChange = sent.method() === "PATCH" && !namesIn(sent.postDataJSON()).includes("One");
    if (isChange) await answers.opened;
    await route.continue();
    if (!isChange) return;
    const answer = await route.request().response();
    await answer?.finished();
    answered += 1;
  });
  await dialog.getByRole("button", { name: "Remove the name One" }).click();
  await dialog.getByRole("button", { name: "Remove the name Two" }).click();
  await expect(dialog.getByRole("listitem")).toHaveText(["Three", "Four"]);
  await expect(field).toBeFocused();
  answers.open();
  await expect.poll(() => answered).toBe(2);
  // Past what the server tells every page of the workspace, which nothing on the screen shows.
  await page.waitForTimeout(600);
  await expect(dialog.getByRole("listitem")).toHaveText(["Three", "Four"]);
  await page.reload();
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: "Other names…" }).click();
  await expect(dialog.getByRole("listitem")).toHaveText(["Three", "Four"]);
});

test("what else a page is called is written in a dialog from the page's menu, kept by the server, and found by", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await page
    .getByRole("tree", { name: "Pages" })
    .getByRole("treeitem", { name: "Annual leave", exact: true })
    .click();
  await expect(heading(page, "Annual leave")).toBeVisible();
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: "Other names…" }).click();
  const dialog = page.getByRole("dialog", { name: "What else “Annual leave” is called" });
  const field = dialog.getByRole("textbox", { name: "Other names" });
  await field.fill("Vacation");
  await field.press("Enter");
  // The name is listed once the server has it, and the field is ready for the next one.
  await expect(dialog.getByRole("listitem")).toHaveText(["Vacation"]);
  await expect(field).toHaveValue("");
  await field.fill("vacation");
  await field.press("Enter");
  await expect(dialog.getByText("The page has that name already.")).toBeVisible();
  await expectAccessible(page);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();

  // The server kept it: a new page load has it, and the switcher finds the page by it.
  await page.reload();
  await expect(tree(page)).toBeVisible();
  await answer(page, () => []);
  await openSwitcher(page);
  await page.keyboard.type("vacat");
  const row = group(page, "Pages").getByRole("option");
  await expect(row).toHaveText([/^Annual leave also Vacation/]);
  await expect(row.locator("mark")).toHaveText([/^Vacat/]);

  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: "Other names…" }).click();
  await dialog.getByRole("button", { name: "Remove the name Vacation" }).click();
  await expect(dialog.getByRole("listitem")).toHaveCount(0);
});
