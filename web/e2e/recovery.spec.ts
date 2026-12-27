import { expect, test, type Page } from "@playwright/test";

import {
  call,
  expectFits,
  newPerson,
  read,
  seeded,
  signIn,
  whoAmI,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible, sizes } from "./support/axe.ts";
import { heading, join, pageIdOf, row } from "./support/pages.ts";

/**
 * A page whose text is damaged on the disk: `recovery.sql` has put two of them into the database
 * before these tests, since nothing else can. Everything from there on is the server's own: it
 * finds the damage, closes the page's socket for it, offers what can still be read, and starts
 * the page over.
 */

const gus = { name: "Gus", email: "gus@example.org", password: "only here for the shopping" };

const W = "/api/workspaces/{workspace_id}";
const P = `${W}/pages/{page_id}`;

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const recovery = (page: Page) => page.getByRole("heading", { level: 2, name: "Recover this page" });
const version = (page: Page) => page.getByRole("group", { name: /^The page as it was on/ });
const text = (page: Page) => page.locator(".ProseMirror");
const saved = (page: Page) =>
  expect(page.locator("[data-save-state]")).toHaveAttribute("title", "Saved");

/** Opens a page of the tree by its title, as Ana. */
async function open(page: Page, title: string): Promise<void> {
  await signIn(page, seeded());
  await row(page, title).click();
  await expect(heading(page, title)).toBeVisible();
}

/** The lines of a page as a program reads them. `code` is what the server refuses with, if it does. */
async function markdown(page: Page): Promise<{ code: string | null; lines: string[] }> {
  const path = { workspace_id: await workspaceId(page, "family"), page_id: pageIdOf(page) };
  const { status, body } = await call(page, `GET ${P}/markdown`, { path });
  if (status !== 200) return { code: read(body, "code"), lines: [] };
  const lines = read(body, "markdown")
    .split("\n")
    .filter((line) => line !== "");
  return { code: null, lines };
}

test("1. a damaged page says so, shows what can still be read, and changes nothing by that", async ({
  page,
}) => {
  await open(page, "Shopping");
  await expect(page.getByText("The text of this page cannot be read")).toBeVisible();
  await expect(recovery(page)).toBeVisible();
  // Its title, its place and the row of tags are as on any page. The text is not there to type in.
  await expect(text(page)).toHaveCount(0);
  await expect(version(page).getByRole("heading", { name: "For Saturday" })).toBeVisible();
  await expect(version(page)).toContainText("Flour, the strong one");
  await expect(version(page)).toContainText("Done: Ask Ben for the tin");
  await expect(version(page).locator("[contenteditable]")).toHaveCount(0);
  await expect(page.getByText("Nothing is changed until you recover it.")).toBeVisible();
  // To a program the page is damaged, before and after somebody has looked at it.
  expect((await markdown(page)).code).toBe("page_damaged");

  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectFits(page);
    await expectAccessible(page);
  }
});

test("2. the version can be copied as text, whatever becomes of the page", async ({ browser }) => {
  const page = await newPerson(browser, { permissions: ["clipboard-read", "clipboard-write"] });
  await open(page, "Shopping");
  await page.getByRole("button", { name: "Copy as text" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Copied" })).toBeVisible();
  expect(await page.evaluate("navigator.clipboard.readText()")).toBe(
    "## For Saturday\n- Eggs\n- Flour, the strong one\n[x] Ask Ben for the tin",
  );
  await page.context().close();
});

test("3. a reader sees the version and cannot recover it; who may change the page recovers it for both", async ({
  page,
  browser,
}) => {
  await open(page, "Shopping");
  const guests = await join(page, browser, gus, "guest");
  const shared = await call(page, `PUT ${P}/access`, {
    path: { workspace_id: await workspaceId(page, "family"), page_id: pageIdOf(page) },
    body: {
      grantee: { kind: "user", user_id: (await whoAmI(guests)).id },
      change: { change: "set", level: "view" },
    },
  });
  expect(shared.status).toBe(204);
  await guests.goto(new URL(page.url()).pathname);
  await expect(recovery(guests)).toBeVisible();
  await expect(version(guests)).toContainText("Eggs");
  await expect(
    guests.getByText("Nothing is changed until somebody who may change this page recovers it."),
  ).toBeVisible();
  await expect(guests.getByRole("button", { name: /^Recover/ })).toHaveCount(0);

  await page.getByRole("button", { name: "Recover this version…" }).click();
  const question = page.getByRole("dialog", { name: "Recover this page?" });
  await expect(question).toContainText(
    "What is damaged is taken out of the page, and kept aside on the server.",
  );
  await expectAccessible(page);
  await question.getByRole("button", { name: "Recover the page" }).click();

  // The page is loaded anew, and is a page again: its text is there to read and to type in.
  await expect(text(page)).toContainText("Flour, the strong one");
  await expect(recovery(page)).toHaveCount(0);
  await expect(page.getByText("The text of this page cannot be read")).toHaveCount(0);
  expect((await markdown(page)).lines).toEqual([
    "## For Saturday",
    "- Eggs",
    "- Flour, the **strong** one",
    "- [x] Ask Ben for the tin",
  ]);

  // The reader is told that there is nothing to recover any more, and gets the page by reloading.
  await expect(guests.getByText(/somebody has recovered it in the meantime/)).toBeVisible({
    timeout: 20_000,
  });
  await guests.getByRole("button", { name: "Reload page" }).click();
  await expect(text(guests)).toContainText("Eggs");
  await guests.context().close();
});

test("4. the recovered page is typed in again, and keeps it", async ({ page }) => {
  await open(page, "Shopping");
  await expect(text(page)).toContainText("Ask Ben for the tin");
  await text(page).getByText("Ask Ben for the tin").click();
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Sugar, after all");
  await saved(page);
  await page.reload();
  await expect(text(page)).toContainText("Sugar, after all");
  await expect(text(page)).toContainText("Flour, the strong one");
  const { lines } = await markdown(page);
  expect(lines).toContain("- Eggs");
  expect(lines.join("\n")).toContain("Sugar, after all");
});

test("5. a page of which nothing can be read starts again empty, after a question", async ({
  page,
}) => {
  await open(page, "Lost");
  await expect(recovery(page)).toBeVisible();
  await expect(
    page.getByText(/No earlier version of this page can be read either\./),
  ).toBeVisible();
  await expect(version(page)).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await expectFits(page);
  await expectAccessible(page);

  await page.getByRole("button", { name: "Start again with an empty page…" }).click();
  const question = page.getByRole("dialog", { name: "Recover this page?" });
  await expect(question).toContainText("The page gets no text at all.");
  await expectFits(page);
  await question.getByRole("button", { name: "Recover the page" }).click();
  await expect(text(page)).toBeVisible();
  await expect(recovery(page)).toHaveCount(0);
  await text(page).click();
  await page.keyboard.type("Found again");
  await saved(page);
  expect((await markdown(page)).lines).toEqual(["Found again"]);
});
