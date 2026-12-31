import { expect, test, type Page } from "@playwright/test";

import { call, claim, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, join, makePage, pageAddress, teamSpace, tree } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** So many lines that the last of them is far below the screen. */
const LINES = 80;

const text = (page: Page) => page.getByRole("textbox", { name: "Page text" });
const mention = (page: Page) => page.locator(".ProseMirror .mention");
const inbox = (page: Page, name: string) =>
  page.getByRole("navigation", { name: "Workspace" }).getByRole("link", { name, exact: true });

/**
 * The whole way of a mention in the text of a page, by two people and with the time that it takes: one writes it, the
 * other is told a minute later, follows it to its place, and finds nothing in the inbox once it is taken away.
 */
test("somebody is mentioned in the text of a page, is told, and is led to the words", async ({
  page,
  browser,
}) => {
  test.setTimeout(240_000);
  await claim(page, ana, "Family");
  const workspace_id = await workspaceId(page, "family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const page_id = await makePage(page, "Plan", general);
  const lines = Array.from({ length: LINES }, (_, n) => `Line ${n + 1}`).join("\n\n");
  const written = await call(page, `PUT ${P}/markdown`, {
    path: { workspace_id, page_id },
    body: { mode: "replace", markdown: lines },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
  const bobs = await join(page, browser, bob, "member");
  await expect(inbox(bobs, "Inbox")).toBeVisible();

  await expect(tree(page)).toBeVisible();
  await page.goto(pageAddress(page_id));
  await expect(heading(page, "Plan")).toBeVisible();
  await expect(page.getByText(`Line ${LINES}`, { exact: true })).toBeAttached();
  await expect(async () => {
    await text(page).click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type(" for @bo");
    await expect(page.getByRole("option", { name: /Bob/ })).toBeVisible({ timeout: 5_000 });
  }).toPass();
  await page.keyboard.press("Enter");
  await expect(mention(page)).toHaveText("@Bob");

  // Bob is anywhere in the workspace, and hears of it without a reload.
  await expect(inbox(bobs, "Inbox 1 unread")).toBeVisible({ timeout: 120_000 });
  await inbox(bobs, "Inbox 1 unread").click();
  const told = bobs.getByRole("link", { name: /Ana mentioned you on Plan/ });
  await expect(told).toBeVisible();
  await expectAccessible(bobs);
  await told.click();
  await expect(heading(bobs, "Plan")).toBeAttached();
  await expect(mention(bobs)).toBeInViewport();
  await expect(text(bobs)).toBeFocused();
  await expect(bobs.locator(".mention[data-led]")).toHaveCount(1);
  // Whoever goes on typing takes nothing away from the others.
  await bobs.keyboard.type("!");
  await expect(mention(bobs)).toHaveText("@Bob");
  await expect(page.locator(".ProseMirror")).toContainText("@Bob!");
  await expect(bobs.locator(".mention[data-led]")).toHaveCount(0);
  await expect(inbox(bobs, "Inbox")).toBeVisible();

  // Ana takes it away, and there is nothing to be led to any more.
  for (const _letter of " !") await page.keyboard.press("Backspace");
  await expect(mention(page)).toHaveText("@Bob");
  await page.keyboard.press("Backspace");
  await expect(mention(page)).toHaveCount(0);
  await inbox(bobs, "Inbox").click();
  await expect(bobs.getByRole("heading", { level: 1, name: "Inbox" })).toBeVisible();
  await expect(told).toHaveCount(0, { timeout: 40_000 });
  await bobs.context().close();
});
