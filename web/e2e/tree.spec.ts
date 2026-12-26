import { expect, test, type Locator, type Page } from "@playwright/test";

import { claim, expectFits, signIn } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const tree = (page: Page) => page.getByRole("tree", { name: "Pages" });
const row = (page: Page, name: string) => tree(page).getByRole("treeitem", { name, exact: true });

/** The names of the rows, top to bottom as they are drawn, also behind an open dialog. */
async function rows(page: Page): Promise<string[]> {
  const drawn = await page.locator('[role="tree"][aria-label="Pages"] [role="treeitem"]').all();
  const placed = await Promise.all(
    drawn.map(async (item) => ({
      name: (await item.getAttribute("aria-label")) ?? "",
      top: (await item.boundingBox())?.y ?? 0,
    })),
  );
  return placed.sort((a, b) => a.top - b.top).map(({ name }) => name);
}

/** Makes a page with "New page", which opens it, and names it in the tree. */
async function newPage(page: Page, title: string): Promise<void> {
  await page.getByRole("button", { name: "New page", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family\/p\/[0-9a-f]{32}$/);
  const made = tree(page).locator('[role="treeitem"][aria-current="page"]');
  await expect(made).toHaveAccessibleName("Untitled");
  await made.focus();
  await page.keyboard.press("F2");
  await page.getByRole("textbox", { name: "Title of the page" }).fill(title);
  await page.keyboard.press("Enter");
  await expect(row(page, title)).toBeFocused();
}

async function menuOf(item: Locator, action: string): Promise<void> {
  await item.click({ button: "right" });
  await item.page().getByRole("menuitem", { name: action }).click();
}

test("Ana makes pages, names them, and finds them in her private space", async ({ page }) => {
  await claim(page, ana, "Family");
  await expect(tree(page)).toBeVisible();
  for (const title of ["Plan", "Budget", "Notes"]) await newPage(page, title);
  expect(await rows(page)).toEqual(["General", "Private", "Plan", "Budget", "Notes"]);
  await expect(row(page, "Plan")).toHaveAttribute("aria-level", "2");
  await expectAccessible(page);
});

test("she moves a page with the keyboard and another by dragging, and a reload keeps both", async ({
  page,
}) => {
  await signIn(page, ana);
  await row(page, "Notes").focus();
  await page.keyboard.press("Alt+ArrowUp");
  await expect.poll(() => rows(page)).toEqual(["General", "Private", "Plan", "Notes", "Budget"]);
  // Shown at once; the mark goes when the server has moved it.
  await expect(row(page, "Notes")).not.toHaveAttribute("aria-busy", "true");

  await row(page, "Budget").dragTo(row(page, "Plan"));
  await expect(row(page, "Budget")).toHaveAttribute("aria-level", "3");
  await expect(row(page, "Plan")).toHaveAttribute("aria-expanded", "true");
  await expect(row(page, "Budget")).not.toHaveAttribute("aria-busy", "true");

  await page.reload();
  await expect(row(page, "Budget")).toHaveAttribute("aria-level", "3");
  expect(await rows(page)).toEqual(["General", "Private", "Plan", "Budget", "Notes"]);
});

test("a move to another space asks first, names the space, and then moves", async ({ page }) => {
  await signIn(page, ana);
  await menuOf(row(page, "Notes"), "Move to…");
  const places = page.getByRole("dialog").getByRole("tree", { name: "Where to" });
  await places.getByRole("treeitem", { name: "General", exact: true }).click();

  const question = page.getByRole("alertdialog", { name: "Move “Notes” to General?" });
  // The tree does not know whom the page is shared with separately, so the sentence goes on.
  await expect(question).toContainText(
    "Everyone who can open General will be able to open this page, and so will",
  );
  // Refused until she agrees: the page is where it was. Which pages are open is kept in each
  // browser, and this one is new, so Plan is closed.
  expect(await rows(page)).toEqual(["General", "Private", "Plan", "Notes"]);
  await question.getByRole("button", { name: "Move", exact: true }).click();
  await expect(question).toBeHidden();
  await expect.poll(() => rows(page)).toEqual(["General", "Notes", "Private", "Plan"]);

  await page.reload();
  await expect(row(page, "Notes")).toBeVisible();
  expect(await rows(page)).toEqual(["General", "Notes", "Private", "Plan"]);
});

test("a page moved to the trash leaves the tree with what is below it", async ({ page }) => {
  await signIn(page, ana);
  await row(page, "Plan").focus();
  await page.keyboard.press("ArrowRight");
  await expect(row(page, "Budget")).toBeVisible();
  await menuOf(row(page, "Plan"), "Move to trash");
  await expect(row(page, "Plan")).toHaveCount(0);
  await expect(row(page, "Budget")).toHaveCount(0);
  await page.reload();
  await expect(row(page, "Notes")).toBeVisible();
  expect(await rows(page)).toEqual(["General", "Notes", "Private"]);
});

test("the tree is in a drawer on a narrow screen, and fits it", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page, ana);
  await page.getByRole("button", { name: "Open sidebar" }).click();
  await expect(row(page, "Notes")).toBeVisible();
  await expectFits(page);
  await expectAccessible(page);
});
