import { expect, test, type Page } from "@playwright/test";

import { link, visitor, write } from "./public-links-page.ts";
import { claim, signIn } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const text = (page: Page) => page.getByRole("textbox", { name: "Page text" });
const list = (page: Page) => page.getByRole("navigation", { name: "Headings of this page" });
const lines = (name: string) => Array.from({ length: 40 }, (_, at) => `${name} ${at}.`);

const PLAN = [
  "[TOC]",
  "# Plan",
  ...lines("First"),
  "## Costs",
  "It is $`a^2+b^2`$ for two.",
  ...lines("Second"),
  "# Later",
  "```math\n\\int_0^1 \\frac{x}{2}\\rule{2em}{1em}\n```",
  ...lines("Third"),
].join("\n\n");

const known = { page: "" };
test.describe.configure({ mode: "serial" });

test("the headings are listed, lead to their places, and fold what is below them", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.page = await makePage(page, "Trip", space);
  await write(page, known.page, PLAN);
  await page.goto(pageAddress(known.page));
  await expect(list(page).getByRole("button")).toHaveText(["Plan", "Costs", "Later"]);
  const heading = page
    .locator('.ProseMirror > [data-kind="heading"]')
    .filter({ hasText: /^Costs/ });
  await heading.hover();
  await heading.getByRole("button", { name: "Show what is below" }).click();
  await expect(text(page).getByText("Second 3.")).toBeHidden();
  await expect(text(page).getByText("Third 0.")).toBeVisible();
  await expect(heading).toBeVisible();

  // It is this person's own, and is there after a reload.
  await page.reload();
  await expect(list(page).getByRole("button")).toHaveText(["Plan", "Costs", "Later"]);
  await expect(text(page).getByText("Second 3.")).toBeHidden();

  // The list leads there, opens what hides it, and follows what somebody types.
  await list(page).getByRole("button", { name: "Costs" }).click();
  await expect(text(page).getByText("Second 3.")).toBeVisible();
  await expect(heading).toBeInViewport();
  await page.keyboard.type(" and more");
  await page.evaluate("document.querySelector('main').scrollTop = 0");
  await expect(list(page).getByRole("button")).toHaveText(["Plan", "Costs and more", "Later"]);
  await expectAccessible(page);
});

test("a toggle that somebody has folded is folded when they come back", async ({ page }) => {
  await signIn(page, ana);
  const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const id = await makePage(page, "Packing", space);
  await write(
    page,
    id,
    "<details>\n<summary>Papers</summary>\n\nPassport\n\n</details>\n\nThen go.",
  );
  await page.goto(pageAddress(id));
  const inside = text(page).getByText("Passport", { exact: true });
  const fold = text(page).getByRole("button", { name: "Show what is below" });
  await fold.click();
  await expect(inside).toBeHidden();
  await page.reload();
  await expect(text(page).getByText("Then go.")).toBeVisible();
  await expect(inside).toBeHidden();
  await fold.click();
  await page.reload();
  await expect(inside).toBeVisible();
});

test("a formula is drawn, opens for who writes it, and is read by a visitor", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.page));
  const inLine = text(page).locator(".formula").first();
  await expect(inLine.locator("msup")).toHaveCount(2);
  await expect(text(page).locator("mfrac")).toHaveCount(1);
  await expect(text(page).locator("mspace[mathbackground]")).toHaveCSS(
    "background-color",
    "rgb(0, 0, 0)",
  );
  await inLine.click();
  const source = text(page).locator(".formula-source:not(.is-drawn)");
  await expect(source).toHaveText("a^2+b^2");
  await page.keyboard.type("+c^2");
  await text(page).getByText("Second 0.").click();
  await expect(inLine.locator("msup")).toHaveCount(3);

  // One is typed in a line between two signs, and money is money.
  await page.keyboard.press("End");
  await page.keyboard.type(" $5 and $6, or $$\\sqrt{x}$$ then");
  await expect(text(page).locator("msqrt")).toHaveCount(1);
  await expect(text(page).getByText("$5 and $6, or")).toBeVisible();

  const { address } = await link(page, known.page, "page");
  const theirs = await visitor(browser);
  await expect(async () => {
    await theirs.page.goto(address);
    await expect(theirs.page.locator("msqrt")).toHaveCount(1, { timeout: 3_000 });
  }).toPass({ timeout: 40_000 });
  await expect(theirs.page.locator("mfrac")).toHaveCount(1);
  await expect(list(theirs.page).getByRole("button")).toHaveText([
    "Plan",
    "Costs and more",
    "Later",
  ]);
  await list(theirs.page).getByRole("button", { name: "Later" }).click();
  await expect(theirs.page.getByRole("heading", { name: "Later" })).toBeInViewport();
  await expectAccessible(theirs.page);
  await theirs.page.context().close();
});
