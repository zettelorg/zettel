import { expect, test, type Page } from "@playwright/test";

import { call, claim, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { type Models, MODEL, startModels } from "./support/models.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";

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
  await page.goto(pageAddress(id));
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
  await expect(card(page).getByRole("button", { name: "Replace" })).toBeVisible();
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toBeFocused();
  await expectAccessible(page);
  await page.keyboard.press("Tab");
  await expect(card(page).getByRole("button", { name: "Replace" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(card(page)).toHaveCount(0);
  await expect(text(page)).toContainText("The plan is good");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(text(page)).toContainText("Teh plan is good");
  expect(models.asked.join("")).not.toContain("Letter");
});

test("whoever writes on the page meanwhile goes on writing", async ({ page }) => {
  await signIn(page, ana);
  await openLetter(page);
  await page.keyboard.press("Shift+Home");
  await bar(page).getByRole("button", { name: "Help" }).click();
  const door = models.hold();
  models.says = "The plan is good";
  await card(page).getByRole("button", { name: "Improve writing" }).click();
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toContainText("The");
  await text(page).click();
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Else");
  door.open();
  await expect(card(page).getByRole("button", { name: "Replace" })).toBeVisible();
  await page.keyboard.type(" where");
  await expect(text(page)).toContainText("Teh plan is goodElse where");
  await card(page).getByRole("button", { name: "Replace" }).click();
  await expect(text(page)).toContainText("The plan is goodElse where");
});

test("one that was stopped is not put in the place of the text", async ({ page }) => {
  await signIn(page, ana);
  await openLetter(page);
  await page.keyboard.press("Shift+Home");
  await bar(page).getByRole("button", { name: "Help" }).click();
  const door = models.hold();
  await card(page).getByRole("button", { name: "Improve writing" }).click();
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toBeVisible();
  await card(page).getByRole("button", { name: "Stop" }).click();
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toBeFocused();
  await expect(card(page).getByRole("button", { name: "Replace" })).toHaveCount(0);
  door.open();
});

test("a press that comes too late for Stop is none on what stands there then", async ({ page }) => {
  await signIn(page, ana);
  await openLetter(page);
  await page.keyboard.press("Shift+Home");
  await bar(page).getByRole("button", { name: "Help" }).click();
  models.says = "The plan is good";
  const door = models.hold();
  await card(page).getByRole("button", { name: "Improve writing" }).click();
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toBeVisible();
  const stop = await card(page).getByRole("button", { name: "Stop" }).boundingBox();
  if (stop === null) throw new Error("Stop is not there");
  const at = [stop.x + stop.width / 2, stop.y + stop.height / 2] as const;
  await page.mouse.move(...at);
  door.open();
  const replace = card(page).getByRole("button", { name: "Replace" });
  await expect(replace).toBeVisible();
  await page.mouse.down();
  await page.mouse.up();
  await expect(text(page)).toContainText("Teh plan is good");
  await expect(card(page)).toBeVisible();
  // From the page a key leads back to the card, and there to the button.
  await text(page).click();
  await page.keyboard.press("Alt+F10");
  await expect(card(page).getByRole("group", { name: "The suggestion" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(text(page)).toContainText("The plan is good");
});

test("the card stays in a window that is lower than it", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 420 });
  await signIn(page, ana);
  await openLetter(page);
  await page.keyboard.press("Shift+Home");
  await bar(page).getByRole("button", { name: "Help" }).click();
  models.says = Array.from({ length: 40 }, (_, line) => `Line ${line} of a long answer.`).join(
    "\n\n",
  );
  await card(page).getByRole("button", { name: "Make longer" }).click();
  await expect(card(page).getByRole("button", { name: "Replace" })).toBeVisible();
  await expect(async () => {
    const box = await card(page).boundingBox();
    expect(box?.y ?? -1).toBeGreaterThanOrEqual(0);
    expect((box?.y ?? 0) + (box?.height ?? 1000)).toBeLessThanOrEqual(420);
  }).toPass();
  // Without a mouse the suggestion is read by the arrows.
  const suggestion = card(page).getByRole("group", { name: "The suggestion" });
  const scrolled = () => page.evaluate("document.querySelector('.hp-text')?.scrollTop ?? NaN");
  await suggestion.focus();
  await page.keyboard.press("Home");
  await expect.poll(scrolled).toBe(0);
  await page.keyboard.press("ArrowDown");
  await expect.poll(scrolled).toBeGreaterThan(0);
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
  // Nothing that changes the page stands where a finger was about to press Stop.
  const door = models.hold();
  await card(page).getByRole("button", { name: "Try again" }).click();
  const stop = await card(page).getByRole("button", { name: "Stop" }).boundingBox();
  door.open();
  const copy = card(page).getByRole("button", { name: "Copy" });
  await expect(copy).toBeVisible();
  const now = await copy.boundingBox();
  expect(Math.abs((stop?.x ?? 0) - (now?.x ?? 99))).toBeLessThan(2);
  expect(Math.abs((stop?.y ?? 0) - (now?.y ?? 99))).toBeLessThan(2);
  await card(page).getByRole("button", { name: "Insert" }).click();
  await expect(text(page)).toContainText("Teh plan is good and it begins today.");
});
