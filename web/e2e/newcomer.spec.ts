import { expect, test } from "@playwright/test";

import { claim, expectFits } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { join, row } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const ben = { name: "Ben", email: "ben@example.org", password: "correct horse battery" };

/** Somebody who has never seen Zettel: what they meet says what it is, and they find their way without the settings. */
test("somebody new finds out what goes where, and makes a space instead of a second workspace", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const first = page.getByRole("region", { name: "Where pages go" });
  await expect(first).toContainText("Spaces are sections of Family, one for each topic.");
  await expect(first).toContainText("Private is for your own pages.");
  await expect(page.getByText("No pages yet. Only you see them.")).toBeVisible();
  await expect(page.getByText(/The \+ beside a space starts one there/)).toBeVisible();
  await expectAccessible(page);

  // She wants a place for the garden, and thinks of a second workspace.
  await page.getByRole("button", { name: /switch workspace$/ }).click();
  await page.getByRole("menuitem", { name: "New workspace…" }).click();
  const workspace = page.getByRole("dialog", { name: "New workspace" });
  await expect(workspace).toContainText("a space in Family is enough");
  await expectAccessible(page);
  await expect(workspace.getByLabel("Name")).toBeFocused();
  await page.keyboard.type("Garden");
  await workspace.getByRole("button", { name: "New space instead…" }).click();
  const space = page.getByRole("dialog", { name: "New space" });
  await expect(workspace).toBeHidden();
  await expect(space).toContainText("A space is a section of Family for one topic.");
  await expect(space.getByLabel("Name")).toHaveValue("Garden");
  await space.getByRole("button", { name: "Create space" }).click();
  await expect(space).toBeHidden();
  await expect(row(page, "Garden")).toBeVisible();

  // The next one by the menu of the heading, with the keyboard.
  await page.getByRole("button", { name: "About spaces" }).focus();
  await page.keyboard.press("Enter");
  const about = page.getByRole("dialog", { name: "About spaces" });
  await expect(about).toContainText("A space is a section of Family");
  await about.getByRole("button", { name: "New space…" }).press("Enter");
  await expect(space.getByLabel("Name")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(space).toBeHidden();

  // What she has read does not come back.
  await first.getByRole("button", { name: "Got it" }).click();
  await expect(first).toBeHidden();
  await expect(page.getByRole("heading", { level: 1, name: "Family" })).toBeFocused();
  await page.reload();
  await expect(row(page, "Garden")).toBeVisible();
  await expect(first).toBeHidden();

  // Ben comes later, on a phone, and may make none. He is told who can.
  const bens = await join(page, browser, ben, "member");
  await bens.setViewportSize({ width: 390, height: 844 });
  await expect(bens.getByRole("region", { name: "Where pages go" })).toBeVisible();
  await expectFits(bens);
  await bens.getByRole("button", { name: "Open sidebar" }).click();
  await bens.getByRole("button", { name: "About spaces" }).click();
  await expect(bens.getByRole("dialog", { name: "About spaces" })).toContainText(
    "The admins of Family make new spaces.",
  );
  await bens.context().close();
});
