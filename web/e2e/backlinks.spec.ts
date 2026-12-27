import { expect, test, type Page } from "@playwright/test";

import { call, claim, expectFits, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import {
  heading,
  join,
  makePage,
  ownSpace,
  pageAddress,
  teamSpace,
  withoutReload,
} from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

const W = "/api/workspaces/{workspace_id}";

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { plan: "", notes: "", secret: "" };

const linked = (page: Page) => page.getByRole("region", { name: "Linked from" });
const text = (page: Page) => page.locator(".ProseMirror");
const saved = (page: Page) =>
  expect(page.locator("[data-save-state]")).toHaveAttribute("title", "Saved");

/** Writes a link to the page called `title` into the text of the page that is open. */
async function linkTo(page: Page, title: string): Promise<void> {
  await expect(text(page)).toBeVisible();
  await text(page).click();
  await page.keyboard.type("see [[");
  const pages = page.getByRole("listbox", { name: "Pages" });
  await expect(pages).toBeVisible();
  await page.keyboard.type(title);
  await expect(pages.getByRole("option").first()).toContainText(title);
  await page.keyboard.press("Enter");
  await expect(text(page).locator("a.page-link")).toHaveText(title);
  await saved(page);
}

test("1. a page lists the pages that link to it, once a link is written and saved", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.plan = await makePage(page, "Plan", general);
  known.notes = await makePage(page, "Notes", general);

  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  // Nothing links here: nothing is said about that, not even a heading.
  await expect(text(page)).toBeVisible();
  await expect(linked(page)).toHaveCount(0);
  await expect(page.getByText(/could not be loaded/)).toHaveCount(0);

  await page.goto(pageAddress(known.notes));
  await linkTo(page, "Plan");

  // The link is found a moment after the text is saved, when the server has read the page again.
  await page.goto(pageAddress(known.plan));
  await expect(async () => {
    await page.reload();
    await expect(linked(page).getByRole("link")).toHaveText(["Notes"], { timeout: 2_000 });
  }).toPass({ timeout: 40_000 });
  await linked(page).getByRole("link", { name: "Notes" }).click();
  await expect(heading(page, "Notes")).toBeFocused();
});

test("2. the list follows a new title and a new link without a reload, and shows each person what they can open", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const bobs = await join(page, browser, bob, "member");
  await bobs.goto(pageAddress(known.plan));
  await expect(linked(bobs).getByRole("link")).toHaveText(["Notes"]);
  const bobStays = await withoutReload(bobs);

  const renamed = await call(page, `PATCH ${W}/pages/{page_id}`, {
    path: { workspace_id: await workspaceId(page, "family"), page_id: known.notes },
    body: { edit: "set_title", title: "Notes of the week" },
  });
  expect(renamed.status).toBe(200);
  await expect(linked(bobs).getByRole("link")).toHaveText(["Notes of the week"]);

  // A page that only Ana can open links here too. She has the page open in another tab, where
  // the link shows by itself once the server has read what she wrote.
  const second = await page.context().newPage();
  await second.goto(pageAddress(known.plan));
  await expect(linked(second).getByRole("link")).toHaveCount(1);
  const secondStays = await withoutReload(second);
  known.secret = await makePage(page, "Presents", { in: "space", space_id: await ownSpace(page) });
  await page.goto(pageAddress(known.secret));
  await linkTo(page, "Plan");
  await expect(linked(second).getByRole("link")).toHaveCount(2, { timeout: 40_000 });
  await expect(linked(second)).toContainText("Presents");
  await secondStays();
  await expectFits(second);
  await expectAccessible(second);

  // He is not told of a page that he cannot open, in the list or by its coming.
  await bobStays();
  await bobs.reload();
  await expect(linked(bobs).getByRole("link")).toHaveText(["Notes of the week"]);
  await bobs.context().close();
});

test("3. a page that goes to the trash is gone from the list without a reload", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(pageAddress(known.plan));
  await expect(linked(page).getByRole("link")).toHaveCount(2);
  await expectFits(page);
  const stays = await withoutReload(page);
  const trashed = await call(page, `POST ${W}/pages/{page_id}/trash`, {
    path: { workspace_id: await workspaceId(page, "family"), page_id: known.notes },
  });
  expect(trashed.status).toBe(204);
  await expect(linked(page).getByRole("link")).toHaveText(["Presents"]);
  await stays();
});
