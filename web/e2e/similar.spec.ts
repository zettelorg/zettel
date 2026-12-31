import { expect, test } from "@playwright/test";

import { claim, workspaceId } from "./support/app.ts";
import { heading, makePage, teamSpace } from "./support/pages.ts";
import { box, group, openSwitcher, pagesFound, searchFor, similarTo } from "./support/search.ts";
import { write } from "./support/typed.ts";

/** Search by meaning as people have it: the image, with the model that is in it. */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const ASKED = "calling in sick";

test("a page is found by what it means, with none of the words", async ({ page }) => {
  // The model reads a page once nobody has changed it for a minute.
  test.setTimeout(240_000);
  await claim(page, ana, "Family");
  const space_id = await teamSpace(page, "General");
  const absence = await makePage(page, "When you are ill", { in: "space", space_id });
  await write(
    page,
    absence,
    "Phone your manager before nine if you are unwell and cannot come to work.",
  );
  const garden = await makePage(page, "Garden", { in: "space", space_id });
  await write(page, garden, "Tomatoes need water every evening, and the hedge is cut each March.");
  const workspace = await workspaceId(page, "family");
  await expect
    .poll(() => similarTo(page, workspace, searchFor(ASKED)), {
      timeout: 180_000,
      intervals: [2_000],
    })
    .toEqual({ meaning: "ready", similar: [absence] });

  await openSwitcher(page);
  await page.keyboard.type(ASKED);
  const similar = group(page, "Similar pages").getByRole("option");
  await expect(similar).toHaveCount(1);
  await expect(similar).toHaveText(/^When you are ill/);
  await expect(similar).toContainText("Phone your manager");
  await expect(pagesFound(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await similar.click();
  await expect(heading(page, "When you are ill")).toBeFocused();
});
