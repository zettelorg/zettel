import { expect, test, type Page } from "@playwright/test";

import { claim, entriesOf, type Person, read } from "./support/app.ts";

/** An open tab, and the app that its server has: the real one in the image, and then a later one. */

const ana: Person = {
  name: "Ana",
  email: "ana@example.org",
  password: "a long enough password",
};

const offer = (page: Page) => page.getByText("Zettel was updated", { exact: true });
const answered = (page: Page) =>
  page.waitForResponse((answer) => answer.url().endsWith("/api/info"));

test("a tab knows its own app, and offers to reload once the server has another", async ({
  page,
}) => {
  await claim(page, ana, "Family");

  // The page has the same text in itself as the server reads out of the image. If the two ever differed,
  // every tab would be told of an update that there was not.
  let answer = answered(page);
  await page.reload();
  expect(read(await (await answer).json(), "ui")).toMatch(/^[0-9a-f]{16}$/);
  await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();
  await expect(offer(page)).toHaveCount(0);

  await page.route("**/api/info", async (route) => {
    const now = await route.fetch();
    const info = Object.fromEntries(entriesOf(await now.json()));
    await route.fulfill({ response: now, json: { ...info, ui: "0123456789abcdef" } });
  });
  answer = answered(page);
  await page.reload();
  await answer;
  await expect(offer(page)).toBeVisible();

  // The press loads the page anew, which is the new app by then.
  await page.unroute("**/api/info");
  answer = answered(page);
  await page.getByRole("button", { name: "Reload", exact: true }).click();
  await answer;
  await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();
  await expect(offer(page)).toHaveCount(0);
});
