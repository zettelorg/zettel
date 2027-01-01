import { expect, test } from "@playwright/test";

import { call, claim, workspaceId } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { MEANING } from "./support/meaning.ts";
import { type Models, startModels } from "./support/models.ts";
import { makePage, teamSpace } from "./support/pages.ts";
import { group, openSwitcher, searchFor, similarTo } from "./support/search.ts";

/**
 * An admin of the server has the pages read by a model of their own: it is tried first, they are told where the text
 * goes, and everybody can read that afterwards. The model is a small one on the same machine.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
let models: Models;

test.beforeAll(async () => {
  models = await startModels();
});

test.afterAll(() => {
  models.close();
});

test("a model of one's own reads the pages after somebody has said yes", async ({ page }) => {
  test.setTimeout(120_000);
  await claim(page, ana, "Family");
  const space_id = await teamSpace(page, "General");
  const car = await makePage(page, "The old automobile", { in: "space", space_id });
  const workspace_id = await workspaceId(page, "family");

  // Without a connection there is a way to one.
  await page.goto("/admin/meaning");
  await expect(page.getByText("The model of this server", { exact: true })).toBeVisible();
  await expect(page.getByText("Nothing leaves this server for it")).toBeVisible();
  await expectAccessible(page);
  const added = await call(page, "POST /api/admin/assistant/connections", {
    body: {
      name: "At home",
      provider: "compatible",
      address: models.address,
      key: { change: "none" },
      models: [],
      reach: { to: "made_by_admins" },
      person_daily_tokens: 1_000,
      workspace_daily_tokens: 1_000,
    },
  });
  expect(added.status).toBe(201);
  await page.reload();

  await page.getByRole("combobox", { name: "Model" }).fill(MEANING);
  await page.getByRole("button", { name: "Try it" }).click();
  await expect(page.getByRole("heading", { name: `${MEANING} can be used` })).toBeVisible();
  await expect(page.getByText(/questions it found the page that answers them/)).toBeVisible();
  // It got made-up text, and nothing of ours.
  expect(models.read.length).toBeGreaterThan(100);
  expect(models.read.join("\n")).not.toContain("The old automobile");
  await expectAccessibleAtEverySize(page);

  await page.getByRole("button", { name: "Use this model…" }).click();
  const question = page.getByRole("alertdialog");
  await expect(question).toContainText("the text of every page goes to 127.0.0.1");
  await expectAccessible(page);
  await question.getByRole("button", { name: "Send the text there" }).click();
  await expect(page.getByText("It has read all pages of the spaces")).toBeVisible({
    timeout: 60_000,
  });
  expect(models.read.join("\n")).toContain("The old automobile");
  await expect
    .poll(() => similarTo(page, workspace_id, searchFor("which vehicle")), { timeout: 30_000 })
    .toEqual({ meaning: "ready", similar: [car] });

  // Whoever opens the search finds it, and everybody can read where the text goes.
  await page.goto("/w/family");
  await openSwitcher(page);
  await page.keyboard.type("which vehicle");
  await expect(group(page, "Similar pages").getByRole("option")).toHaveText(/^The old automobile/);
  await page.goto("/w/family/settings/general");
  await expect(page.getByRole("region", { name: "Search by meaning" })).toContainText("127.0.0.1");
  await expectAccessible(page);

  await page.goto("/admin/meaning");
  await page.getByRole("button", { name: "Use the model of this server…" }).click();
  const back = page.getByRole("alertdialog");
  await back.getByRole("button", { name: "Use the model of this server" }).click();
  await expect(page.getByText("The model of this server", { exact: true })).toBeVisible();
});
