import { expect, test } from "@playwright/test";

import {
  addPicture,
  blocks,
  compose,
  dragBlock,
  dragHasBegun,
  lines,
  menu,
  openPage,
  shown,
} from "./blocks-page.ts";
import { comeToRest } from "./support/rest.ts";

/** What goes wrong easily: a slash that is no question, keys that take too much, a drag that leaves the screen. */

test("a slash in a sentence is a slash, and one behind a word of a script without spaces asks", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("1 / 2");
  await expect(menu(page)).toBeHidden();
  await page.keyboard.press("Enter");
  await page.keyboard.type("km / h");
  await page.keyboard.press("Enter");
  expect(await shown(page)).toEqual(["1 / 2", "km / h", ""]);
  await page.keyboard.type("and/or 1/2");
  await expect(menu(page)).toBeHidden();
  await page.keyboard.press("Enter");
  await page.keyboard.insertText("計画");
  await page.keyboard.type("/");
  await expect(menu(page)).toBeVisible();
  await page.keyboard.type("quote");
  await page.keyboard.press("Enter");
  expect((await shown(page)).slice(3)).toEqual(["計画", "quote:"]);
});

test("the first Ctrl+A takes the text of the block, and a typed address becomes a link", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "keep me", "replace me");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("new");
  expect(await shown(page)).toEqual(["keep me", "new"]);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Escape");
  await expect(blocks(page).first()).toHaveClass(/is-selected/);
  await page.keyboard.press("Enter");

  await page.keyboard.type(" see https://example.org/docs and more");
  const link = blocks(page).last().locator("a");
  await expect(link).toHaveText("https://example.org/docs");
  await expect(link).toHaveAttribute("href", "https://example.org/docs");
  // Typed out again: " and more" is one undo, the link another, and the address stays as text.
  await page.keyboard.press("ControlOrMeta+z");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(blocks(page).last().locator("a")).toHaveCount(0);
  await expect(blocks(page).last()).toContainText("https://example.org/docs");
});

test("a block is dragged past the edge of the screen, and the handle is there again afterwards", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, ...Array.from({ length: 45 }, (_, index) => `line ${index}`));
  await blocks(page).first().scrollIntoViewIfNeeded();
  await blocks(page).nth(1).hover();
  const grip = page.getByRole("button", { name: "Block actions" });
  await grip.hover();
  await page.mouse.down();
  const height = page.viewportSize()?.height ?? 720;
  // Over the text, wherever that is in the window: beside it nothing takes a block.
  const text = await blocks(page).first().boundingBox();
  if (!text) throw new Error("The first block is not drawn");
  const x = text.x + 60;
  await page.mouse.move(x, 300, { steps: 4 });
  await dragHasBegun(page);
  // Held at the lower edge, the page scrolls under the pointer until its end is in view.
  await page.mouse.move(x, height - 6, { steps: 4 });
  await expect(blocks(page).last()).toBeInViewport({ timeout: 15_000 });
  const last = await blocks(page).last().boundingBox();
  if (!last) throw new Error("The last block is not drawn");
  await page.mouse.move(x, last.y + last.height - 2, { steps: 3 });
  await expect(page.locator("[data-drop-line]")).toBeVisible();
  await page.mouse.up();
  const texts = await shown(page);
  expect(texts.slice(0, 2)).toEqual(["line 0", "line 2"]);
  expect(texts.at(-1)).toBe("line 1");
  // The handle comes back for the next block, and takes a click again.
  await blocks(page).nth(40).hover();
  await expect(grip).toBeVisible();
  await expect(grip.locator("..")).toHaveCSS("opacity", "1");
});

/**
 * How far the menu of blocks stands from the line it was asked in, both read in one look: read one
 * after the other, a page that is still scrolling gives each from another moment.
 */
const GAP = `(() => {
  const menu = document.querySelector('[role="listbox"][aria-label="Blocks"]');
  const line = document.querySelectorAll(".ProseMirror > .blk")[29];
  if (!menu || !line) return null;
  return Math.round(menu.getBoundingClientRect().top - line.getBoundingClientRect().top);
})()`;

test("a menu and a bar stay with their text when the page scrolls", async ({ page }) => {
  await openPage(page);
  await lines(page, ...Array.from({ length: 60 }, (_, index) => `line ${index}`));
  // A line in the middle of the page, so that there is room to scroll both ways. Going up to it
  // leaves it just inside the top of what is seen, with its menu below it.
  for (let step = 0; step < 30; step++) await page.keyboard.press("ArrowUp");
  await page.keyboard.press("End");
  await page.keyboard.type(" /");
  await expect(menu(page)).toBeVisible();
  const gap = (): Promise<unknown> => page.evaluate(GAP);
  // Measured once the page has come to rest after the keys, which scrolled it.
  await comeToRest(page);
  const before = await gap();
  // The pointer is on the line itself, at its far end: over the menu the wheel would turn the
  // menu's list and never the page.
  const line = await blocks(page).nth(29).boundingBox();
  if (!line) throw new Error("Not drawn");
  await page.mouse.move(line.x + line.width - 8, line.y + line.height / 2);
  const scrolled = () => page.evaluate("document.querySelector('main')?.scrollTop ?? 0");
  const from = await scrolled();
  // The page moves down under the pointer: the line stays in view, further from the top.
  await page.mouse.wheel(0, -60);
  await expect.poll(scrolled).toBeLessThan(Number(from));
  await expect(menu(page)).toBeVisible();
  await expect.poll(gap).toBe(before);
  // Scrolled out of view, the text takes its menu along: nothing floats over other lines.
  await page.mouse.wheel(0, -6000);
  await expect(menu(page)).toBeHidden();
});

test("dragging one of several chosen blocks moves all of them", async ({ page }) => {
  await openPage(page);
  await lines(page, "one", "two", "three", "four");
  await blocks(page).nth(1).locator(".blk-text").click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Shift+ArrowDown");
  await blocks(page).nth(2).hover();
  await page.getByRole("button", { name: "Block actions" }).hover();
  await page.mouse.down();
  const top = await blocks(page).first().boundingBox();
  if (!top) throw new Error("The first block is not drawn");
  await page.mouse.move(top.x + 80, top.y + 40, { steps: 3 });
  await page.mouse.move(top.x + 80, top.y + 2, { steps: 6 });
  await page.mouse.up();
  expect(await shown(page)).toEqual(["two", "three", "one", "four"]);
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).toEqual(["one", "two", "three", "four"]);
});

test("a word composed with an input method does not write over chosen blocks", async ({ page }) => {
  await openPage(page);
  await lines(page, "one", "two", "three");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Shift+ArrowUp");
  await expect(blocks(page).nth(1)).toHaveClass(/is-selected/);
  await compose(page, "日");
  const texts = await shown(page);
  expect(texts.join(" ")).toContain("one");
  expect(texts.join(" ")).toContain("two");
  expect(texts.join(" ")).toContain("three");
});

test("undo after a control of a block is the page's own, and the browser's never runs", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("```");
  await page.keyboard.type("let a = 1;");
  const code = page.locator('[data-block="codeBlock"] code');
  const copy = page.getByRole("button", { name: "Copy code" });
  // What was typed in one go is one stretch for undo: it goes whole, and comes back whole.
  await copy.click();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(code).toHaveText("");
  await page.keyboard.press("ControlOrMeta+Shift+z");
  await expect(code).toHaveText("let a = 1;");
  // With the keyboard on the button itself, the keys mean the same.
  await copy.focus();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(code).toHaveText("");
  await page.keyboard.press("ControlOrMeta+y");
  await expect(code).toHaveText("let a = 1;");
  await expect(copy).toBeFocused();
  // The browser's own command, as its menu gives it, without a key that a page could take.
  await code.click();
  await page.keyboard.press("ControlOrMeta+End");
  const browser = await page.context().newCDPSession(page);
  await browser.send("Input.dispatchKeyEvent", { type: "rawKeyDown", commands: ["undo"] });
  await page.keyboard.type("!");
  await expect(code).toHaveText("let a = 1;!");
});

test("a block is dragged straight down on a phone, and a right-to-left one keeps its depth", async ({
  page,
}) => {
  // The page is made where the sidebar is a column: on a phone the button for it is in a drawer.
  await openPage(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await lines(page, "one", "two", "three");
  await dragBlock(page, 0, 2);
  expect(await shown(page)).toEqual(["two", "one", "three"]);
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await lines(page, "مرحبا", "سلام", "شكرا");
  await dragBlock(page, 2, 1);
  expect(await shown(page)).toEqual(["مرحبا", "شكرا", "سلام"]);
  // Let go at the side its lines begin on, it is a line of the page and nobody's child.
  for (const index of [0, 1, 2]) {
    await expect(blocks(page).nth(index)).toHaveCSS("padding-right", "0px");
  }
});

test("a picture that is copied while its file is on the way gets the file as well", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("one");
  await page.keyboard.press("Enter");
  await addPicture(page);
  const pictures = page.locator('[data-block="image"]');
  await pictures.first().click();
  await page.keyboard.press("ControlOrMeta+d");
  await expect(pictures).toHaveCount(2);
  await expect(pictures.first().getByRole("img")).toBeVisible();
  await expect(pictures.last().getByRole("img")).toBeVisible();
  // Cut and pasted, it is the same picture in another place.
  await page.keyboard.press("ControlOrMeta+x");
  await expect(pictures).toHaveCount(1);
  await blocks(page).first().locator(".blk-text").click();
  await page.keyboard.press("ControlOrMeta+v");
  await expect(pictures).toHaveCount(2);
  await expect(pictures.last().getByRole("img")).toBeVisible();
});
