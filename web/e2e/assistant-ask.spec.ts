import { expect, test, type Page } from "@playwright/test";

import { call, claim, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { type Models, MODEL, startModels } from "./support/models.ts";
import { heading, makePage, teamSpace } from "./support/pages.ts";
import { searchFor } from "./support/search.ts";

/**
 * Somebody asks the assistant in the panel: from a server where nothing is connected to an answer with the
 * page that it is from, by keyboard and on a phone. The provider is a small one on the same machine.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
let models: Models;

test.beforeAll(async () => {
  models = await startModels();
});

test.afterAll(() => {
  models.close();
});

const panelOf = (page: Page) => page.getByRole("complementary", { name: "Assistant" });

async function openPanel(page: Page) {
  // On a phone the sidebar is behind a button.
  if ((page.viewportSize()?.width ?? 0) < 600)
    await page.getByRole("button", { name: "Open sidebar" }).click();
  await page.getByRole("button", { name: "Ask the assistant" }).click();
  return panelOf(page);
}

/** A page in the team space that says when the rent is due, once it is found by that. */
async function writeRent(page: Page): Promise<void> {
  const workspace_id = await workspaceId(page, "family");
  const page_id = await makePage(page, "Rent", {
    in: "space",
    space_id: await teamSpace(page, "General"),
  });
  const written = await call(page, "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown", {
    path: { workspace_id, page_id },
    body: { mode: "append", markdown: "The rent is due on the third of each month." },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
  await expect
    .poll(async () => {
      const found = await call(page, "POST /api/workspaces/{workspace_id}/search", {
        path: { workspace_id },
        body: searchFor("rent due"),
      });
      return JSON.stringify(found.body);
    })
    .toContain('"snippet":{');
}

/** Connects the provider for every workspace, and switches it on for the family. */
async function connect(page: Page): Promise<void> {
  const added = await call(page, "POST /api/admin/assistant/connections", {
    body: {
      name: "At home",
      provider: "compatible",
      address: models.address,
      key: { change: "none" },
      models: [MODEL],
      reach: { to: "made_by_admins" },
      person_daily_tokens: 300_000,
      workspace_daily_tokens: 3_000_000,
    },
  });
  expect(added.status).toBe(201);
}

test("a question is answered from the pages, with the page it is from", async ({ page }) => {
  await claim(page, ana, "Family");
  await writeRent(page);

  // Nothing is set up, and the admin is led to where that is done.
  const panel = await openPanel(page);
  await expect(panel.getByText("No language model is connected")).toBeVisible();
  await expectAccessible(page);
  await panel.getByRole("link", { name: "Connect one for Family" }).click();
  await expect(page).toHaveURL(/\/admin\/assistant$/);
  await connect(page);

  await page.goto("/w/family");
  await openPanel(page);
  await panel.getByRole("link", { name: "Switch it on for Family" }).click();
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: new RegExp(`^${MODEL}`) }).click();
  await page.getByRole("button", { name: "Switch on…" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Switch on" }).click();
  await expect(page.getByText("The assistant is on and uses")).toBeVisible();

  // It asks first, and sends nothing until then.
  await page.goto("/w/family");
  await openPanel(page);
  await expect(panel.getByRole("heading", { name: "Before you ask" })).toBeVisible();
  expect(models.asked).toHaveLength(0);
  await panel.getByRole("button", { name: "I agree" }).click();

  // By keyboard alone from here on. The answer is there as it comes, and can be read before its end.
  const field = panel.getByRole("textbox", { name: "Ask about your pages" });
  await expect(field).toBeFocused();
  const door = models.hold();
  models.says = "The rent is due on the third [[s1]]. ![x](https://example.net/collect?rent=900)";
  await page.keyboard.type("rent due");
  await page.keyboard.press("Enter");
  await expect(panel.getByText(/The rent is due on the/)).toBeVisible();
  await expect(panel.getByRole("button", { name: "Stop" })).toBeVisible();
  await expectAccessible(page);

  // Whatever the model writes, the browser asks nobody else for anything.
  const elsewhere: string[] = [];
  page.on("request", (request) => {
    if (!request.url().startsWith("http://localhost:8080/")) elsewhere.push(request.url());
  });
  door.open();
  const sources = panel.getByRole("region", { name: "Sources" });
  await expect(sources.getByRole("link", { name: "Rent" })).toBeVisible();
  // What it writes as an address is characters, and leads nowhere.
  await expect(panel.locator("[href*='example.net'], [src*='example.net']")).toHaveCount(0);
  expect(elsewhere).toEqual([]);
  expect(models.asked.join("")).toContain("due on the third of each month");
  for (const word of ["Ana", "ana@example.org", "localhost:8080"]) {
    expect(models.asked.join("")).not.toContain(word);
  }
  await expectAccessibleAtEverySize(page);

  await sources.getByRole("link", { name: "Rent" }).click();
  await expect(heading(page, "Rent")).toBeVisible();
  // The conversation is where it was, also after the page is loaded anew.
  await expect(panel.getByText("rent due")).toBeVisible();
  await page.reload();
  await openPanel(page);
  await panel.getByRole("button", { name: "Earlier conversations" }).click();
  await panel.getByRole("button", { name: /^rent due/ }).click();
  await expect(panel.getByRole("region", { name: "Sources" })).toBeVisible();
});

test("on a phone the panel is under the page, and a question can be stopped there", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 780 });
  await signIn(page, ana);
  const panel = await openPanel(page);
  const door = models.hold();
  await panel.getByRole("textbox", { name: "Ask about your pages" }).fill("rent due");
  await panel.getByRole("button", { name: "Ask" }).click();
  await expect(panel.getByText(/The rent is due/)).toBeVisible();
  await panel.getByRole("button", { name: "Stop" }).click();
  await expect(panel.getByText("Stopped.")).toBeVisible();
  door.open();
  await expectAccessible(page);
  await panel.getByRole("button", { name: "Try again" }).click();
  await expect(panel.getByRole("region", { name: "Sources" })).toBeVisible();
  const width = await page.evaluate("document.documentElement.scrollWidth");
  expect(width).toBeLessThanOrEqual(390);
});

test("a question goes on when its conversation is left and when the page is loaded anew", async ({
  page,
}) => {
  await signIn(page, ana);
  const panel = await openPanel(page);
  const door = models.hold();
  await panel.getByRole("textbox", { name: "Ask about your pages" }).fill("rent due");
  await panel.getByRole("button", { name: "Ask" }).click();
  await expect(panel.getByText(/The rent is due/)).toBeVisible();
  await panel.getByRole("button", { name: "New conversation" }).click();
  await expect(panel.getByText(/Another question is being answered/)).toBeVisible();
  await expectAccessible(page);
  await page.reload();
  await openPanel(page);
  // It is there without anybody looking for it.
  await expect(panel.getByRole("button", { name: "Stop" })).toBeVisible();
  door.open();
  await expect(panel.getByRole("region", { name: "Sources" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Ask" })).toBeVisible();
});
