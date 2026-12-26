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

  // The title search is WebAssembly, which the page's Content-Security-Policy has to allow. These eight
  // bytes are the smallest module there is.
  const smallest = "WebAssembly.compile(Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0)).then(String)";
  expect(await page.evaluate(smallest)).toBe("[object WebAssembly.Module]");

  await expectAccessible(page);
  expect(errors).toEqual([]);
});
