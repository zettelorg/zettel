import { expect, type Locator, type Page, test } from "@playwright/test";

import { addPicture, blocks, openPage, pull } from "./blocks-page.ts";
import { link, visitor } from "./public-links-page.ts";
import { expectFits } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { pageIdOf } from "./support/pages.ts";

/**
 * How code and pictures look is a part of the page: whoever writes it chooses, and everybody who
 * reads it sees the same, a visitor with a public link too.
 */

const LONG =
  "const a_long_line_of_code = that_does_not_fit_beside_the_others(at_all, in_any_way); ";
const code = LONG.repeat(4).trim();

/** Whether there is more of the code than its block shows, in the editor and for a visitor. */
const isCut = (page: Page): Promise<boolean> =>
  page.evaluate<boolean>(
    `(({ scrollWidth, clientWidth }) => scrollWidth > clientWidth)(document.querySelector("main pre"))`,
  );

/** How far the picture is from the two sides of the text, in pixels. */
async function gaps(picture: Locator, room: Locator): Promise<{ before: number; after: number }> {
  const [inner, outer] = await Promise.all([picture.boundingBox(), room.boundingBox()]);
  if (!inner || !outer) throw new Error("The picture is not drawn");
  return {
    before: inner.x - outer.x,
    after: outer.x + outer.width - inner.x - inner.width,
  };
}

/** Gives the page a public link and opens it as somebody without an account, once it has `seen`. */
async function visit(page: Page, seen: (theirs: Page) => Locator): Promise<Page> {
  const browser = page.context().browser();
  if (!browser) throw new Error("There is no browser");
  const { address } = await link(page, pageIdOf(page), "page");
  const { page: theirs } = await visitor(browser);
  // A visitor reads what is settled, which a page that is open becomes a moment after it was written.
  await expect(async () => {
    await theirs.goto(address);
    await expect(seen(theirs)).toBeVisible({ timeout: 2_000 });
  }).toPass({ timeout: 40_000 });
  return theirs;
}

test("long lines of code scroll until somebody wraps them, for everybody who reads the page", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("```");
  await page.keyboard.type(code);
  const pre = blocks(page).first().locator("pre");
  expect(await isCut(page)).toBe(true);
  await page.getByRole("button", { name: "Wrap lines" }).click();
  await expect.poll(() => isCut(page)).toBe(false);
  // The caret is where it was, and the letter is a part of the code.
  await page.keyboard.type("!");
  await expect(pre.locator("code")).toHaveText(`${code}!`);
  await expectFits(page);
  await expectAccessible(page);

  const theirs = await visit(page, (at) => at.locator("main pre:not([data-scrolls])"));
  expect(await isCut(theirs)).toBe(false);

  // The menu of the block has the same, and says how it is.
  await page.keyboard.press("ControlOrMeta+/");
  const entry = page.getByRole("menuitemcheckbox", { name: "Wrap lines" });
  await expect(entry).toBeChecked();
  await entry.click();
  await expect.poll(() => isCut(page)).toBe(true);
  await expect(async () => {
    await theirs.reload();
    await expect(theirs.locator("main pre[data-scrolls]")).toBeVisible({
      timeout: 2_000,
    });
  }).toPass({ timeout: 40_000 });
  // The code scrolls in its block, and the page of the visitor does not.
  expect(await isCut(theirs)).toBe(true);
  await expectFits(theirs);
  await theirs.getByRole("button", { name: "Code. The arrow keys scroll it." }).focus();
  await theirs.keyboard.press("ArrowRight");
  await expect
    .poll(() => theirs.evaluate<number>(`document.querySelector("main pre").scrollLeft`))
    .toBeGreaterThan(0);
  await expectAccessible(theirs);
  // Paper does not scroll, so nothing of the code may be beside its block there.
  await theirs.emulateMedia({ media: "print" });
  expect(await isCut(theirs)).toBe(false);
});

test("a picture is put to the left, in the middle or to the right, and is pulled at its free side", async ({
  page,
}) => {
  await openPage(page);
  const block = await addPicture(page);
  const picture = block.getByRole("img");
  await expect(picture).toBeVisible();
  const room = block.locator(".blk-figure-room");
  const handle = block.getByRole("slider", { name: "Width" });
  // The picture goes from under the pointer, and its buttons with it. So the block says where it is.
  const choose = async (name: string, align: string) => {
    await picture.hover();
    await block.getByRole("button", { name }).click();
    await expect(block).toHaveAttribute("data-align", align);
  };

  // Half as wide as the text, so that every place is another one.
  await picture.hover();
  await handle.focus();
  await page.keyboard.press("Home");
  for (let step = 0; step < 8; step++) await page.keyboard.press("ArrowRight");
  await expect(block).toHaveAttribute("data-width", "50");
  const left = await gaps(picture, room);
  expect(left.before).toBeLessThan(1);

  await choose("Centre", "center");
  const middle = await gaps(picture, room);
  expect(Math.abs(middle.before - middle.after)).toBeLessThan(2);
  expect(middle.before).toBeGreaterThan(20);
  await expectAccessible(page);

  await choose("Right", "end");
  const right = await gaps(picture, room);
  expect(right.after).toBeLessThan(1);
  expect(right.before).toBeGreaterThan(40);

  // At the right it is pulled at its left side, and grows to the left.
  await picture.hover();
  await pull(page, handle, { x: -60 });
  await expect.poll(async () => (await gaps(picture, room)).before).toBeLessThan(right.before - 40);
  expect((await gaps(picture, room)).after).toBeLessThan(1);

  const theirs = await visit(page, (at) => at.locator('main figure[data-align="end"] img'));
  const shown = await gaps(theirs.locator("main figure img"), theirs.locator(".rb-blk").first());
  expect(shown.after).toBeLessThan(1);
  expect(shown.before).toBeGreaterThan(40);
});
