import { expect, test, type Page } from "@playwright/test";

import { call, claim, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { type Models, MODEL, startModels } from "./support/models.ts";
import { makePage, teamSpace } from "./support/pages.ts";

/**
 * Somebody has help with a text that they have marked: by keyboard, with a language model on the same machine, and on
 * a phone. Nothing on the page changes before they say so, and one undo takes it back.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
let models: Models;

test.beforeAll(async () => {
  models = await startModels();
});

test.afterAll(() => {
  models.close();
});

const text = (page: Page) => page.locator(".ProseMirror");
const card = (page: Page) => page.getByRole("dialog", { name: "Help with the text" });
const bar = (page: Page) => page.getByRole("toolbar", { name: "Formatting" });

/** The family has the assistant, and Ana has agreed. */
async function setUp(page: Page): Promise<void> {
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
  const { body } = added;
  if (typeof body !== "object" || body === null || !("id" in body) || typeof body.id !== "string")
    throw new Error("no id");
  const path = { workspace_id: await workspaceId(page, "family") };
  const choice = { connection_id: body.id, model: MODEL };
  const chosen = await call(page, "PUT /api/workspaces/{workspace_id}/assistant/settings", {
    path,
    body: { choice },
  });
  expect(chosen.status).toBe(204);
}

async function openLetter(page: Page): Promise<void> {
  const id = await makePage(page, "Letter", {
    in: "space",
    space_id: await teamSpace(page, "General"),
  });
  await page.goto(`/w/family/p/${id}`);
  await text(page).click();
  await page.keyboard.type("Teh plan is good");
}

test("marked text is corrected by keyboard, and one undo takes it back", async ({ page }) => {
  await claim(page, ana, "Family");
  // Without a language model nothing of it is in the bar.
  await openLetter(page);
  await page.keyboard.press("Shift+Home");
  await expect(bar(page)).toBeVisible();
  await expect(bar(page).getByRole("button", { name: "Help" })).toHaveCount(0);

  await setUp(page);
  await page.reload();
  await text(page).click();
  await page.keyboard.press("End");
  await page.keyboard.press("Shift+Home");
  await expect(bar(page).getByRole("button", { name: "Help" })).toBeVisible();
  await page.keyboard.press("Alt+F10");
  await page.keyboard.press("Enter");
  await expect(card(page).getByText("Before you ask")).toBeVisible();
  await expectAccessible(page);
  await page.keyboard.press("Enter");
  await expect(card(page).getByRole("textbox")).toBeVisible();
  expect(models.asked).toHaveLength(0);
  await expectAccessibleAtEverySize(page);

  const door = models.hold();
  models.says = "The plan is good";
  await card(page).getByRole("button", { name: "Fix spelling and grammar" }).press("Enter");
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toContainText("The");
  await expect(text(page)).toContainText("Teh plan is good");
  await expectAccessible(page);
  door.open();
  await expect(card(page).getByRole("button", { name: "Replace" })).toBeFocused();
  await expectAccessible(page);
  await page.keyboard.press("Enter");
  await expect(card(page)).toHaveCount(0);
  await expect(text(page)).toContainText("The plan is good");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(text(page)).toContainText("Teh plan is good");
  expect(models.asked.join("")).not.toContain("Letter");
});

test("on a phone the card is at the bottom, and text is written from the menu of blocks", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 780 });
  await signIn(page, ana);
  await openLetter(page);
  models.says = "and it begins today.";
  await page.keyboard.type(" /conti");
  await page.getByRole("option", { name: /Continue writing/ }).click();
  await expect(card(page).getByRole("button", { name: "Insert" })).toBeVisible();
  const box = await card(page).boundingBox();
  expect(Math.round((box?.y ?? 0) + (box?.height ?? 0))).toBe(780);
  await expectAccessible(page);
  await card(page).getByRole("button", { name: "Insert" }).click();
  await expect(text(page)).toContainText("Teh plan is good and it begins today.");
});
