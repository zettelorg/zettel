import { expect, test } from "@playwright/test";

import { blocks, lines, openAsReader, openPage, openSame, shown } from "./blocks-page.ts";
import { expectAccessible } from "./support/axe.ts";

/** Blocks with somebody else on the page: one who edits too, and one who may only read. */

test("a second person sees what the first does to a block, and loses nothing typed in it", async ({
  page,
}) => {
  await openPage(page, "pair");
  await lines(page, "shopping", "milk");
  const other = await openSame(page, "pair");
  await expect(blocks(other).nth(1)).toHaveText("milk");
  // Bob types in the block while Ana makes it a to-do and moves it up.
  await blocks(other).nth(1).locator(".blk-text").click();
  await other.keyboard.press("End");
  await other.keyboard.type(" and bread");
  await page.bringToFront();
  await page.keyboard.press("ControlOrMeta+/");
  await page.getByRole("menuitem", { name: /^Turn into/ }).click();
  await page.getByRole("menuitem", { name: /^To-do list/ }).click();
  await page.keyboard.press("ControlOrMeta+Shift+ArrowUp");
  for (const tab of [page, other]) {
    await expect.poll(() => shown(tab)).toEqual(["todo:milk and bread", "shopping"]);
  }
});

test("the field of a link writes to its text, wherever somebody else has pushed it meanwhile", async ({
  page,
}) => {
  await openPage(page, "link");
  await page.keyboard.type("read the docs");
  for (let step = 0; step < 4; step++) await page.keyboard.press("Shift+ArrowLeft");
  await page.keyboard.press("ControlOrMeta+k");
  const address = page.getByRole("textbox", { name: "Address" });
  await expect(address).toBeFocused();
  const other = await openSame(page, "link");
  // A click on the first letter puts the caret in front of it.
  await blocks(other)
    .first()
    .locator(".blk-text")
    .click({ position: { x: 1, y: 10 } });
  await other.keyboard.type("Please ");
  await page.bringToFront();
  await expect(blocks(page).first()).toContainText("Please read the docs");
  await address.fill("example.org/docs");
  await page.keyboard.press("Enter");
  for (const tab of [page, other]) {
    await expect(blocks(tab).first().locator("a")).toHaveText("docs");
  }
});

test("the field of a link stays open when somebody moves its block, and no letter of the address is written into the page", async ({
  page,
}) => {
  await openPage(page, "moved");
  await lines(page, "first", "read the docs today", "last");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("End");
  for (let step = 0; step < 6; step++) await page.keyboard.press("ArrowLeft");
  for (let step = 0; step < 4; step++) await page.keyboard.press("Shift+ArrowLeft");
  await page.keyboard.press("ControlOrMeta+k");
  const address = page.getByRole("textbox", { name: "Address" });
  await expect(address).toBeFocused();
  await page.keyboard.type("exam");
  const other = await openSame(page, "moved");
  await blocks(other).nth(1).locator(".blk-text").click();
  await other.keyboard.press("ControlOrMeta+Shift+ArrowDown");
  await page.bringToFront();
  await expect(blocks(page).last()).toHaveText("read the docs today");
  await expect(address).toBeFocused();
  await page.keyboard.type("ple.org");
  await page.keyboard.press("Enter");
  for (const tab of [page, other]) {
    expect(await shown(tab)).toEqual(["first", "last", "read the docs today"]);
    await expect(blocks(tab).last().locator("a")).toHaveText("docs");
    await expect(blocks(tab).last().locator("a")).toHaveAttribute("href", "https://example.org");
  }
});

test("somebody who may only read can open a toggle and follow a link, and change nothing", async ({
  page,
  browser,
}) => {
  await openPage(page, "readers");
  await page.keyboard.type("[] milk");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Backspace");
  await page.keyboard.type("> more");
  await page.keyboard.press("Enter");
  await page.keyboard.type("inside");
  const reader = await openAsReader(browser, page, "readers");
  await expect(blocks(reader)).toHaveCount(3);

  const box = reader.getByRole("checkbox", { name: "Done" });
  await box.click({ force: true });
  await expect(box).not.toBeChecked();
  await blocks(reader).first().hover();
  await expect(reader.getByRole("button", { name: "Block actions" })).toBeHidden();
  await blocks(reader).first().locator(".blk-text").click();
  await reader.keyboard.type("x");
  await reader.keyboard.press("ControlOrMeta+Enter");
  await blocks(reader).first().locator(".blk-text").dblclick();
  await expect(reader.getByRole("toolbar", { name: "Formatting" })).toBeHidden();
  // What changes nothing for anybody else still works: a toggle closes for this reader alone.
  await reader.getByRole("button", { name: "Show what is below" }).click();
  await expect(blocks(reader).nth(2)).toBeHidden();
  await expect(blocks(page).nth(2)).toBeVisible();
  for (const tab of [reader, page]) {
    expect(await shown(tab)).toEqual(["todo:milk", "toggle:more", "inside"]);
    await expect(tab.getByRole("checkbox", { name: "Done" })).not.toBeChecked();
  }
  await expectAccessible(reader);
});
