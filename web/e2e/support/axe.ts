import { AxeBuilder } from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";

// Light last, because that is how Playwright starts a page.
const themes = ["dark", "light"] as const;

/**
 * Fails when axe finds a problem on the page as it is now, in either theme. The page has to follow
 * the system's theme, so a test that chooses one cannot use this afterwards.
 */
export async function expectAccessible(page: Page): Promise<void> {
  const problems: string[] = [];
  for (const theme of themes) {
    await page.emulateMedia({ colorScheme: theme });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    const { violations } = await new AxeBuilder({ page }).analyze();
    for (const { id, help, nodes } of violations) {
      const places = nodes.map((node) => node.target.join(" ")).join(", ");
      problems.push(`${theme}: ${id}: ${help} (${places})`);
    }
  }
  expect(problems).toEqual([]);
}
