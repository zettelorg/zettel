import type { Page } from "@playwright/test";

/**
 * Waits until nothing on the page fades or moves any more. What has faded in by half has half the contrast,
 * and what is still growing is smaller than it will be.
 * What goes round for ever, such as a spinner, is not waited for. Nor is what is not drawn, as the text
 * of a closed `details`: a change of the theme starts transitions there that never run and never end.
 */
export async function comeToRest(page: Page): Promise<void> {
  // As text, like all code here that runs in the page: these files are compiled for Node.
  // What has just come begins to move in the next frame, and nothing says so before.
  await page.evaluate(
    "new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))",
  );
  await page.evaluate(`Promise.allSettled(
    document.getAnimations()
      .filter(({ effect }) => effect?.target?.checkVisibility() !== false)
      .filter(({ effect }) => effect?.getComputedTiming().endTime !== Infinity)
      .map((animation) => animation.finished),
  ).then(() => undefined)`);
}
