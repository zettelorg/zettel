import { expect, test } from "@playwright/test";

import { expectSaved, text } from "./coedit-page.ts";
import { claim, fillSignIn, itemsIn, call } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { join, makePage, ownSpace, pageAddress, row, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const ben = { name: "Ben", email: "ben@example.org", password: "tidy otter marmalade" };
const cy = { name: "Cy", email: "cy@example.org", password: "quiet maple harbour" };

// The second test signs in to the server that the first one has claimed.
test.describe.configure({ mode: "serial" });

test("Ben deletes his account, and what he wrote with others is there without his name", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const bens = await join(page, browser, ben, "member");
  const general = await teamSpace(bens, "General");
  const shared = await makePage(bens, "Soup", { in: "space", space_id: general });
  await makePage(bens, "Diary", { in: "space", space_id: await ownSpace(bens) });

  await bens.goto("/account/profile");
  await bens.getByRole("button", { name: "Delete account…" }).click();
  const dialog = bens.getByRole("dialog", { name: "Delete your account?" });
  await expect(dialog.getByRole("link", { name: "As Markdown" })).toBeVisible();
  await expectAccessible(bens);
  // Another tab has words that cannot be stored now: he is asked before the account goes.
  const other = await bens.context().newPage();
  await other.goto(pageAddress(shared));
  await expectSaved(other);
  await text(other).click();
  await other.context().setOffline(true);
  await other.keyboard.type("one more line");
  await dialog.getByRole("button", { name: "Delete my account" }).click();
  await bens.getByRole("button", { name: "Keep my account" }).click();
  await expect(dialog).toBeVisible();
  await other.context().setOffline(false);
  await expectSaved(other);
  await dialog.getByRole("button", { name: "Delete my account" }).click();
  await expect(bens).toHaveURL(/\/login/);
  await fillSignIn(bens, ben);
  await expect(bens.getByRole("alert")).toBeVisible();

  await page.goto(pageAddress(shared));
  await expect(row(page, "Soup")).toBeVisible();
  await expect
    .poll(async () => {
      await page.goto("/w/family/settings/members");
      await expect(page.getByRole("row", { name: /^Ana/ })).toBeVisible();
      return page.getByRole("row", { name: /^(Ben|Deleted person)/ }).count();
    })
    .toBe(0);
  const { body } = await call(page, "GET /api/admin/users");
  expect(JSON.stringify(itemsIn(body))).not.toContain(ben.email);
});

test("an admin deletes the account of somebody else, and the address is free again", async ({
  page,
  browser,
}) => {
  await page.goto("/login");
  await fillSignIn(page, ana);
  await expect(page).toHaveURL(/\/w\/family/);
  const cys = await join(page, browser, cy, "member");
  await page.goto("/admin/users");
  await page.getByRole("button", { name: "Actions for Cy" }).click();
  await page.getByRole("menuitem", { name: "Delete account…" }).click();
  const dialog = page.getByRole("dialog", { name: "Delete the account of Cy?" });
  await expect(dialog).toContainText("disable it instead");
  await dialog.getByRole("button", { name: "Delete account" }).click();
  await expect(page.getByRole("row", { name: /^Cy/ })).toBeHidden();
  await cys.goto("/");
  await expect(cys).toHaveURL(/\/login/);

  const second = await join(page, browser, cy, "member");
  await expect(second.getByRole("button", { name: "Account: Cy" })).toBeVisible();
});
