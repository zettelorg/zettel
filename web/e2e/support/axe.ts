import { AxeBuilder } from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";

import { expectFits } from "./app.ts";

/** A desktop, and a phone. */
export const sizes = [
  { width: 1280, height: 800 },
  { width: 390, height: 844 },
];

// Light last, because that is how Playwright starts a page.
const themes = ["dark", "light"] as const;

/**
 * Waits until nothing on the page fades or moves any more. What has faded in by half has half the contrast.
 * What goes round for ever, such as a spinner, is not waited for. Nor is what is not drawn, as the text
 * of a closed `details`: a change of the theme starts transitions there that never run and never end.
 */
async function comeToRest(page: Page): Promise<void> {
  // As text, like all code here that runs in the page: these files are compiled for Node.
  await page.evaluate(`Promise.allSettled(
    document.getAnimations()
      .filter(({ effect }) => effect?.target?.checkVisibility() !== false)
      .filter(({ effect }) => effect?.getComputedTiming().endTime !== Infinity)
      .map((animation) => animation.finished),
  ).then(() => undefined)`);
}

/**
 * Fails when axe finds a problem on the page as it is now, in either theme. The page has to follow
 * the system's theme, so a test that chooses one cannot use this afterwards.
 *
 * `part` is for a menu that is open: it alone is looked at, because it belongs to none of the parts that a
 * page is divided into, and what is behind it is hidden meanwhile.
 */
export async function expectAccessible(page: Page, part?: "[role=menu]"): Promise<void> {
  const problems: string[] = [];
  for (const theme of themes) {
    await page.emulateMedia({ colorScheme: theme });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    await comeToRest(page);
    const axe = new AxeBuilder({ page });
    const { violations } = await (part === undefined ? axe : axe.include(part)).analyze();
    for (const { id, help, nodes } of violations) {
      const places = nodes.map((node) => node.target.join(" ")).join(", ");
      problems.push(`${theme}: ${id}: ${help} (${places})`);
    }
  }
  expect(problems).toEqual([]);
}

/** The same on a desktop and on a phone, where it also has to fit the width. */
export async function expectAccessibleAtEverySize(page: Page): Promise<void> {
  const before = page.viewportSize();
  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectFits(page);
    await expectAccessible(page);
  }
  if (before !== null) await page.setViewportSize(before);
}
