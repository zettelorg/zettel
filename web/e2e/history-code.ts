import { expect, type Locator, type Page, test } from "@playwright/test";

import { openWith } from "./blocks-html-page.ts";
import { write } from "./public-links-page.ts";
import { pageIdOf } from "./support/pages.ts";
import { HELD_AT_MOST, longestHold, watchHolds } from "./support/timing.ts";

/**
 * Code in an older version of a page, by itself and compared with the page now. The colours of code
 * are many small pieces, and a long line of them must not hold the page of whoever looks at a version:
 * a block of code is as wide as its place, so no browser has to ask the line how wide it would like to
 * be. One engine took seconds for that answer, so this is run in each.
 */

/** How many blocks of code the older version has. */
const BLOCKS = 12;

/**
 * One line of JSON of 3,997 pieces, which is just under what gets its colours at all (`MOST_PIECES`),
 * and without a space in it. Each differs by its end.
 */
const line = (at: number): string => `${"1,".repeat(1_998)}"${String(at).padStart(6, "0")}"`;

const OLDER = [
  "Above the code",
  ...Array.from({ length: BLOCKS }, (_, at) => `\`\`\`json\n${line(at)}\n\`\`\``),
].join("\n\n");

/** Of every block of code in the dialog: how wide it is, and how wide what is in it. */
const WIDTHS = `
  [...document.querySelectorAll("[role=dialog] .rb pre")]
    .map((code) => [code.clientWidth, code.scrollWidth])
`;

/**
 * Reads the version from its top to its end, and says how long the page was held at most until then. Code gets its
 * colours near the screen: the first block has them at once, the last one only when the reader comes by, and each keeps
 * them.
 */
async function heldWhileRead(page: Page, shown: Locator): Promise<number> {
  const block = (at: number): Locator => shown.locator("pre").nth(at);
  const pieces = (at: number): Locator => block(at).locator("[class^=tok-]");
  await expect(pieces(0).first()).toBeVisible({ timeout: 60_000 });
  await expect(pieces(BLOCKS - 1)).toHaveCount(0);
  for (let at = 0; at < BLOCKS; at += 1) {
    await block(at).scrollIntoViewIfNeeded();
    await expect(pieces(at).first()).toBeVisible({ timeout: 60_000 });
  }
  const coloured = shown.locator("pre").filter({ has: page.locator("[class^=tok-]") });
  await expect(coloured).toHaveCount(BLOCKS);
  return longestHold(page);
}

/** Every line scrolls in its block: no block is as wide as its line, and none is wider than another. */
async function expectScrolls(page: Page, shown: Locator): Promise<void> {
  await expect(shown.locator("pre")).toHaveCount(BLOCKS);
  const widths = await page.evaluate<[number, number][]>(WIDTHS);
  const own = widths[0]?.[0] ?? 0;
  expect(own).toBeGreaterThan(0);
  for (const [block, inside] of widths) {
    expect(block).toBe(own);
    expect(inside).toBeGreaterThan(block);
  }
  // Nothing of a line makes the dialog itself wider than the window.
  const dialog = `document.querySelector("[role=dialog] .rb")`;
  expect(await page.evaluate<boolean>(`${dialog}.scrollWidth > ${dialog}.clientWidth`)).toBe(false);
}

/** Declares the test for the engine of the file that calls this. */
export function compares(): void {
  test("an older version with long lines of coloured code leaves the page to whoever looks at it, also when it is compared", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await openWith(page, [{ line: "Before" }]);
    // A program that replaces the text keeps what was there as a version.
    await write(page, pageIdOf(page), OLDER);
    await write(page, pageIdOf(page), "Above the code");
    await expect(page.getByRole("main").getByText("Above the code")).toBeVisible();
    await watchHolds(page);

    await page.getByRole("button", { name: /^Edited/ }).click();
    const versions = page.getByRole("dialog", { name: "Version history" });
    const shown = versions.locator(".rb");
    await expect(async () => {
      await versions
        .locator("label")
        .filter({ hasText: /Before a program replaced the text/ })
        .first()
        .click();
      await expect(shown.locator("pre").first()).toBeVisible({ timeout: 5_000 });
    }).toPass({ timeout: 60_000 });
    const alone = await heldWhileRead(page, shown);
    await expectScrolls(page, shown);

    await versions.getByRole("switch", { name: "Compare with the page now" }).click();
    await expect(shown.locator("[data-change]")).toHaveCount(BLOCKS);
    const compared = await heldWhileRead(page, shown);
    await expectScrolls(page, shown);

    console.log(
      `the page was never held longer than ${alone.toFixed(0)} ms by the version, ` +
        `and ${compared.toFixed(0)} ms by its comparison`,
    );
    expect(Math.max(alone, compared), "the longest hold, in ms").toBeLessThan(HELD_AT_MOST);
  });
}
