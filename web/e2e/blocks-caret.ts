import { expect, test } from "@playwright/test";

import { lines, openPage, shown } from "./blocks-page.ts";
import { ROWS } from "./blocks-rows.ts";

/** Every row of `ROWS` as a test, in the browser of the file that calls this. */
export function caretStays(): void {
  for (const [step, { page: typed, act, then }] of Object.entries(ROWS)) {
    test(`after "${step}" a letter goes where somebody would go on typing`, async ({ page }) => {
      await openPage(page);
      await lines(page, ...typed);
      await act(page);
      await page.keyboard.type("X");
      if (typeof then === "function") await then(page);
      else expect(await shown(page)).toEqual(then);
    });
  }
}
