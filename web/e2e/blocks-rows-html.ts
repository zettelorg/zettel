import { expect } from "@playwright/test";

import { pull, shown } from "./blocks-page.ts";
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
      // A new block is higher than this source until it has said how high it is, and its handle
      // goes up when it does: it is as low as a block can be.
      await expect(slider).toHaveAttribute("aria-valuenow", "40");
      await pull(page, slider, { y: 90 });
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["codeBlock:<b>a</b>X"]);
      await expect(page.locator("[data-height]")).toHaveCount(1);
    },
  },
} satisfies Record<string, Row>;
