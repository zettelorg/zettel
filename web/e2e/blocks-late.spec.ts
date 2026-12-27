import { expect, test } from "@playwright/test";

import { addPicture, blocks, holdParts, lines, openPage, shown } from "./blocks-page.ts";
import { picture } from "./blocks-row.ts";
import { ROWS } from "./blocks-rows.ts";

/**
 * The same steps while the files of the editor that are fetched after its first one are held back,
 * as on a slow network. Each is done at once, or says that it is loading, and what comes later
 * does nothing to a page that somebody went on writing meanwhile.
 */
for (const [step, { page: typed, act, then, late }] of Object.entries(ROWS)) {
  if (late === "at once") {
    test(`"${step}" is done at once, before the rest of the editor has come`, async ({ page }) => {
      const release = await holdParts(page);
      await openPage(page);
      await lines(page, ...typed);
      await act(page);
      await page.keyboard.type("X");
      if (typeof then === "function") await then(page);
      else expect(await shown(page)).toEqual(then);
      const before = await shown(page);
      await release();
      expect(await shown(page)).toEqual(before);
    });
  } else if (typeof late === "object" && "control" in late) {
    test(`"${step}" has nothing to press before the handle has come, and is there afterwards`, async ({
      page,
    }) => {
      const release = await holdParts(page);
      await openPage(page);
      await lines(page, ...typed);
      await late.reach(page);
      await expect(late.control(page)).toHaveCount(0);
      // Writing goes on without the handle, at the top of the page.
      await page.keyboard.press("ControlOrMeta+Home");
      await page.keyboard.type("Z");
      const before = await shown(page);
      await release();
      // Its coming does nothing to the page, and it stands at the block the pointer comes to next.
      expect(await shown(page)).toEqual(before);
      await late.reach(page);
      await expect(late.control(page)).toBeVisible();
      await page.keyboard.type("X");
      await expect(blocks(page).first()).toContainText("ZX");
    });
  } else if (late !== "drawn later") {
    test(`"${step}" shows that it waits, and what comes later leaves the page alone`, async ({
      page,
    }) => {
      const release = await holdParts(page);
      await openPage(page);
      await lines(page, ...typed);
      await late.begin(page);
      await expect(late.meanwhile(page)).toBeVisible();
      await late.leave?.(page);
      // Somebody who does not wait goes on writing at the top of the page.
      await page.keyboard.press("ControlOrMeta+Home");
      await page.keyboard.type("Z");
      const before = await shown(page);
      await release();
      await late.arrived?.(page);
      expect(await shown(page)).toEqual(before);
      await page.keyboard.type("X");
      await expect(blocks(page).first()).toContainText("ZX");
    });
  }
}

const drawnLater = Object.entries(ROWS)
  .filter(([, row]) => row.late === "drawn later")
  .map(([step]) => `"${step}"`);

test(`${drawnLater.join(", ")}: the block stands at once, with nothing to press before its controls have come`, async ({
  page,
}) => {
  const release = await holdParts(page);
  await openPage(page);
  await lines(page, "one", "");
  await addPicture(page);
  await expect(picture(page)).toBeVisible();
  for (const role of ["button", "slider", "textbox"] as const) {
    await expect(picture(page).getByRole(role)).toHaveCount(0);
  }
  await release();
  await expect(picture(page).getByRole("img")).toBeVisible();
  await expect(picture(page).getByRole("slider", { name: "Width" })).toHaveCount(1);
});
