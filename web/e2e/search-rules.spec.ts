import { expect, test } from "@playwright/test";

import { call, claim, read, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, makePage, teamSpace, tree } from "./support/pages.ts";
import {
  answer,
  box,
  group,
  hit,
  inText,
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

test.describe("the two rules of the switcher, with answers that come late", () => {
  /** Twenty pages that only the test's server knows, made of one that is there. */
  const hits = (node: unknown, from: number) =>
    Array.from({ length: 20 }, (_, at) => {
      const number = String(from + at).padStart(2, "0");
      const id = `01900000-0000-7000-8000-0000000000${number}`;
      const page = { ...(typeof node === "object" ? node : {}), id, title: `Hit ${number}` };
      return hit(page);
    });

  test("“More results” keeps the selection in its place, and then selects the first new page", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const node = (await nodes(page)).get("Apple pie");
    await page.route(SEARCH, async (route) => {
      const sent: unknown = route.request().postDataJSON();
      const first =
        typeof sent === "object" && sent !== null && "after" in sent && sent.after === null;
      // The second part takes a while.
      if (!first) await new Promise((resolve) => setTimeout(resolve, 700));
      await route.fulfill({
        json: {
          hits: hits(node, first ? 10 : 30),
          read_as: [],
          index: { index: "ready" },
          next: first ? "more" : null,
        },
      });
    });
    await openSwitcher(page);
    await page.keyboard.type("hit");
    await expect(inText(page)).toHaveCount(21);
    await expect(selected(page)).toHaveText(/^Hit 10/);
    for (let step = 0; step < 20; step += 1) await page.keyboard.press("ArrowDown");
    await expect(selected(page)).toHaveText("More results");
    const list = page.getByRole("listbox", { name: "Find a page" }).locator("..");
    const scrolledTo = async () => Number(await list.evaluate("(list) => list.scrollTop"));
    const scrolled = await scrolledTo();
    expect(scrolled).toBeGreaterThan(0);

    await page.keyboard.press("Enter");
    // While the part is on its way: the same row, the same place, and Enter opens nothing.
    await expect(selected(page)).toHaveText("Looking for more…");
    expect(await scrolledTo()).toBe(scrolled);
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/\/w\/family$/);
    // The part is there: its first page is selected, where the row was.
    await expect(inText(page)).toHaveCount(40);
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
    const asked = await answer(page, (sent) => {
      const filters: unknown =
        typeof sent === "object" && sent !== null && "filters" in sent ? sent.filters : [];
      const filtered = Array.isArray(filters) && filters.length > 0;
      return [hit(all.get(filtered ? "Annual leave" : "Minutes of May"))];
    });
    // The tags take most of a second.
    await page.route("**/api/workspaces/*/tags*", async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 900));
      await route.continue();
    });
    await openSwitcher(page);
    await page.keyboard.type("tag:recipes zebra");
    await page.keyboard.press("Enter");
    await expect(page.getByText("Loading the tags…")).toBeVisible();
    expect(asked).toEqual([]);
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
});

test.describe("what else a page is called", () => {
  test("is written in a dialog from the page's menu, kept by the server, and found by", async ({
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
    await expect(row.locator("mark")).toHaveText(["Vacat"]);

    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Page actions" }).click();
    await page.getByRole("menuitem", { name: "Other names…" }).click();
    await dialog.getByRole("button", { name: "Remove the name Vacation" }).click();
    await expect(dialog.getByRole("listitem")).toHaveCount(0);
  });
});
