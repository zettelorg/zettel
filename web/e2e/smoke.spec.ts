import { expect, test } from "@playwright/test";

import { expectAccessible } from "./support/axe.ts";

test("the first page loads without an error and is accessible", async ({ page }) => {
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(`${message.text()} (${message.location().url})`);
  });
  page.on("pageerror", (error) => errors.push(String(error)));

  await page.goto("/");
  await expect(page).toHaveTitle(/Zettel/);
  await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();

  await expectAccessible(page);
  expect(errors).toEqual([]);
});
