import { expect } from "@playwright/test";

import { blocks } from "./blocks-page.ts";
import type { Row } from "./blocks-row.ts";

/** What a person names in a line, a page or somebody, as rows for `ROWS`. */
export const NAMED_ROWS = {
  pageLink: {
    page: ["see [["],
    late: "at once",
    act: async (page) => {
      await expect(page.getByRole("listbox", { name: "Pages" })).toBeVisible();
      await page.keyboard.press("Enter");
    },
    then: async (page) => {
      await expect(page.locator(".ProseMirror a.page-link")).toHaveCount(1);
      await expect(blocks(page).first()).toHaveText(/^see .+ X$/);
    },
  },
  mention: {
    page: ["see @"],
    late: "at once",
    act: async (page) => {
      const list = page.getByRole("listbox", { name: "People and pages" });
      await expect(list.getByRole("group", { name: "People" })).toBeVisible();
      await page.keyboard.press("Enter");
    },
    then: async (page) => {
      await expect(page.locator(".ProseMirror .mention")).toHaveCount(1);
      await expect(blocks(page).first()).toHaveText(/^see @.+ X$/);
    },
  },
  // The page is made first: the letter is typed before its block arrives, and stays where it was.
} satisfies Partial<Record<string, Row>>;
