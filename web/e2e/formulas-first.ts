import { expect, type Locator, type Page, test } from "@playwright/test";

import { write } from "./public-links-page.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";
import { arrive, goTo, movesDuring, press, text } from "./view-stays-page.ts";

/**
 * **A page that begins with a formula shows it drawn until somebody is in it.** The selection of a page that nobody has
 * been on is at its beginning, and each engine gives the focus and puts the caret in its own way, so this runs in each.
 */

/** It is drawn on one line, and its source needs several: a formula that opens moves all that is below it. */
const SOURCE = `${"{}".repeat(200)}x^2`;
const TEXT = [
  `$\`${SOURCE}\`$ so`,
  ...Array.from({ length: 80 }, (_, at) => `Line ${at} of many.`),
].join("\n\n");

const formula = (page: Page) => text(page).locator(".formula");
const source = (page: Page) => text(page).locator(".formula-source:not(.is-drawn)");
const line = (page: Page, at: number) => text(page).getByText(`Line ${at} of many.`);

async function expectDrawn(page: Page): Promise<void> {
  await expect(formula(page).locator("msup")).toBeVisible();
  await expect(source(page)).toHaveCount(0);
}
async function expectSource(page: Page, says = SOURCE): Promise<void> {
  await expect(source(page)).toHaveText(says);
  await expect(formula(page)).toHaveCount(0);
}

/** Looks at every picture of the page from now on: whether the formula is open, and where the line below it is. */
const WATCH = `(() => {
  const below = document.querySelectorAll(".ProseMirror > *")[3];
  const seen = { opened: 0, places: new Set(), pictures: 0 };
  window.watched = seen;
  const look = () => {
    if (window.watched !== seen) return;
    if (document.querySelector(".formula-source:not(.is-drawn)")) seen.opened += 1;
    seen.places.add(below.getBoundingClientRect().top);
    seen.pictures += 1;
    requestAnimationFrame(look);
  };
  look();
})()`;
const pictures = (more: number) => `new Promise((end) => {
  let left = ${more};
  const look = () => (left-- === 0 ? end() : requestAnimationFrame(look));
  look();
})`;

/** Does something while the formula is drawn, which it stays all the while, with the text where it was. */
async function staysDrawn(page: Page, act: () => Promise<void>): Promise<void> {
  await page.evaluate(WATCH);
  await act();
  await page.evaluate(pictures(10));
  const places = await page.evaluate<number[]>("[...window.watched.places]");
  expect(places.map((place) => place - (places[0] ?? 0))).toEqual([0]);
  expect(await page.evaluate("window.watched.opened")).toBe(0);
  await expectDrawn(page);
}

/** Presses as a hand does, which takes longer than a browser needs to give the focus and to put the caret. */
async function pressOn(thing: Locator): Promise<void> {
  const page = thing.page();
  await thing.hover();
  await page.mouse.down();
  await page.evaluate(pictures(10));
  await page.mouse.up();
}

async function toAnotherTabAndBack(page: Page): Promise<void> {
  const other = await page.context().newPage();
  await other.goto("about:blank");
  await other.bringToFront();
  await other.close();
  await page.bringToFront();
  // What a window does to the text whose tab it shows again. A browser without a screen leaves it out.
  await page.evaluate(`(() => {
    const at = document.activeElement;
    const isIn = at !== null && at !== document.body;
    if (isIn) at.blur();
    window.dispatchEvent(new Event("blur"));
    window.dispatchEvent(new Event("focus"));
    if (isIn) at.focus({ preventScroll: true });
  })()`);
}

/** What stands above the text, such as the tags of the page, is there a moment after it. */
const SETTLED = `new Promise((end) => {
  let [was, same] = [NaN, 0];
  const look = () => {
    const now = document.querySelector(".ProseMirror").getBoundingClientRect().top;
    same = now === was ? same + 1 : 0;
    was = now;
    if (same === 30) end();
    else requestAnimationFrame(look);
  };
  look();
})`;

/** Opens a page of its own that begins with a formula, as somebody does who comes to read. */
async function open(page: Page): Promise<void> {
  await arrive(page);
  const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const id = await makePage(page, "Formula first", space);
  await write(page, id, TEXT);
  await page.goto(pageAddress(id));
  await expectDrawn(page);
  await expect(text(page)).toHaveAttribute("contenteditable", "true");
  await page.evaluate(SETTLED);
}

export function formulaFirst(): void {
  test("a formula at the start is drawn when the page opens, and when somebody comes back to the tab", async ({
    page,
  }) => {
    await open(page);
    await staysDrawn(page, () => toAnotherTabAndBack(page));
  });

  test("a press elsewhere leaves it drawn and the view where it was, also back in the tab", async ({
    page,
  }) => {
    await open(page);
    await staysDrawn(page, () => pressOn(line(page, 5)));
    await expect(text(page)).toBeFocused();
    await staysDrawn(page, () => toAnotherTabAndBack(page));
    await expect(text(page)).toBeFocused();
    await page.keyboard.type("!");
    await expect(text(page).locator(":scope > *").nth(6)).toContainText("!");

    // And the same for a first press far down, where nobody sees the formula.
    await page.reload();
    await expectDrawn(page);
    await goTo(line(page, 60));
    expect(await movesDuring(page, () => press(line(page, 60)))).toEqual([]);
    expect(await movesDuring(page, () => toAnotherTabAndBack(page))).toEqual([]);
    await expectDrawn(page);
  });

  test("a press on it shows its source, with the caret at its end, also back in the tab", async ({
    page,
  }) => {
    await open(page);
    await pressOn(formula(page));
    await expectSource(page);
    await toAnotherTabAndBack(page);
    await expectSource(page);
    await page.keyboard.type("+y");
    await expectSource(page, `${SOURCE}+y`);
    await pressOn(line(page, 5));
    await expectDrawn(page);
  });

  test("the arrow keys lead into it and show its source, and out of it", async ({ page }) => {
    await open(page);
    await pressOn(line(page, 0));
    await page.keyboard.press("Home");
    await staysDrawn(page, () => page.keyboard.press("ArrowLeft"));
    // Over the word behind it.
    for (const _ of " so") await page.keyboard.press("ArrowLeft");
    await expectSource(page);
    await page.keyboard.press("ArrowLeft");
    await expectSource(page);
    await toAnotherTabAndBack(page);
    await expectSource(page);
    await page.keyboard.type("3");
    await expectSource(page, `${SOURCE.slice(0, -1)}32`);
    for (const _ of "2 so") await page.keyboard.press("ArrowRight");
    await expectDrawn(page);
  });

  test("the keyboard alone comes into the text in front of it, and its first step into it", async ({
    page,
  }) => {
    await open(page);
    await staysDrawn(page, () => text(page).focus());
    await page.keyboard.press("ArrowRight");
    await expectSource(page);
    // That step has led to its end, as a press does.
    await page.keyboard.type("+y");
    await expectSource(page, `${SOURCE}+y`);
  });
}
