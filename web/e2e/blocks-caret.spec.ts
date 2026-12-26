import { expect, test } from "@playwright/test";

import { blocks, fromBlockMenu, lines, openPage, paste, shown } from "./blocks-page.ts";
import { picture, withPicture } from "./blocks-row.ts";
import { ROWS } from "./blocks-rows.ts";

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

test("a letter never takes the place of a picture, whatever was deleted or pasted beside it", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "one", "two");
  await withPicture(page);
  await page.keyboard.type("last");
  const there = async () => {
    await page.keyboard.type("X");
    await expect(picture(page)).toHaveCount(1);
  };
  // "two" is chosen and deleted, by the key and by its menu; then a block is pasted beside the picture.
  await blocks(page).nth(1).locator(".blk-text").click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Delete");
  await there();
  await blocks(page).last().locator(".blk-text").click();
  await fromBlockMenu(page, "Delete");
  await there();
  await blocks(page).first().locator(".blk-text").click();
  await paste(page, "<p>pasted</p><hr>", "pasted");
  await there();
  await expect(page.locator('[data-block="divider"]')).toHaveCount(1);
  // Whole blocks are chosen with Escape: Enter with Shift is no way to delete them.
  await blocks(page).first().locator(".blk-text").click();
  await page.keyboard.press("Escape");
  const before = await shown(page);
  await page.keyboard.press("Shift+Enter");
  expect(await shown(page)).toEqual(before);
  await page.keyboard.press("Escape");
  // A picture that a click chose is left alone by it as well.
  await page.keyboard.press("ControlOrMeta+End");
  await picture(page).getByRole("img").click();
  await page.keyboard.press("Shift+Enter");
  await there();
});
