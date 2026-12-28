import { expect } from "@playwright/test";

import { shown } from "./blocks-page.ts";
import type { Row } from "./blocks-row.ts";

/** What a person does to an HTML block, as rows for `ROWS`. */
export const HTML_ROWS = {
  // The caret stays in the source, wherever the block shows it.
  view: {
    page: ["/html", "<b>a</b>"],
    late: "drawn later",
    act: async (page) => {
      await page.getByRole("button", { name: "HTML actions" }).click();
      await page.getByRole("menuitem", { name: "Show as code" }).click();
    },
    then: async (page) => {
      await expect(page.getByRole("combobox", { name: "Language" })).toHaveText(/HTML/);
      expect(await shown(page)).toEqual(["codeBlock:<b>a</b>X"]);
    },
  },
  height: {
    page: ["/html", "<b>a</b>"],
    late: "drawn later",
    act: async (page) => {
      const slider = page.getByRole("slider", { name: "Height" });
      const handle = await slider.boundingBox();
      if (!handle) throw new Error("The handle is not drawn");
      const [x, y] = [handle.x + handle.width / 2, handle.y + handle.height / 2];
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x, y + 90, { steps: 4 });
      await page.mouse.up();
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["codeBlock:<b>a</b>X"]);
      await expect(page.locator("[data-height]")).toHaveCount(1);
    },
  },
} satisfies Record<string, Row>;
