import { expect, type Locator, type Page, test } from "@playwright/test";

import { openWith, putBlocks } from "./blocks-html-page.ts";
import { blocks, dragBlock } from "./blocks-page.ts";
import {
  ask,
  heardOf,
  keysHeard,
  LISTENER,
  playerOf,
  presses,
  pressOn,
  TAKES_WHEN_TOLD,
  tellToTake,
  TOOK_KEYBOARD,
  YOUTUBE,
} from "./embeds-keys.ts";
import { type Others, shows, VIDEO, VIDEO_FRAME } from "./embeds-page.ts";

/**
 * A player that plays on while another block is moved across it, one that is loaded anew while it is shown, and one
 * whose block comes back. Each engine gives a frame other powers, so these run in each, beside the walls.
 */

const text = (page: Page): Locator => page.locator(".ProseMirror");
const again = (block: Locator): Locator => block.getByRole("button", { name: "Show the video" });

/** Puts the caret at the end of the first line, as a reader does who goes on writing there. */
async function intoFirstLine(page: Page): Promise<Locator> {
  const line = page.locator(".blk-text").first();
  await line.click();
  await page.keyboard.press("End");
  return line;
}

/**
 * Has the player take the keyboard: says the name of its site until the player says that it heard,
 * or is gone. A frame that has only just been drawn has no document yet that could hear anything,
 * and one that is closed for what it took may not get to say so.
 */
async function taken(page: Page, others: Others): Promise<void> {
  const took = () => heardOf(others.soFar).filter((what) => what === "<took>").length;
  const before = took();
  await expect
    .poll(async () => {
      await tellToTake(page, YOUTUBE);
      return took() > before || (await page.locator("iframe.blk-embed-frame").count()) === 0;
    })
    .toBe(true);
  // What the browser made of that has been seen before the reader types.
  await others.news(page);
}

/**
 * A place in the window where a press gives the keyboard to nothing: no field, no button, no text
 * of the page and no frame is there.
 */
const BESIDE = `(() => {
  const takes = 'a, button, input, textarea, select, label, summary, iframe, [tabindex], [contenteditable="true"]';
  for (let y = innerHeight - 6; y > 0; y -= 12) {
    for (let x = innerWidth - 6; x > 0; x -= 12) {
      const at = document.elementFromPoint(x, y);
      if (at !== null && at.closest(takes) === null) return [x, y];
    }
  }
  return null;
})()`;

/**
 * Has the browser load the player anew, as it does with each frame that leaves the document and comes back: after a
 * press in the frame that was there, this one has had none.
 */
const ANEW = `(() => {
  const frame = document.querySelector("iframe.blk-embed-frame");
  frame.parentElement.append(frame);
})()`;

/**
 * Whether a player that was loaded anew can take the keyboard with no press in its new frame, in
 * each engine today. Where it can, it is closed for that, and where it cannot it stays.
 */
const TAKES_ANEW: Record<string, boolean> = { chromium: false, firefox: true, webkit: true };

function theKeyboardComesBack(): void {
  /** A player with a press in it, across which the reader drags a line, and goes on writing in that. */
  async function dragged(page: Page, others: Others) {
    await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }, { line: "below" }]);
    const block = shows(page, "embed");
    await ask(block, others);
    await pressOn(page, block);
    await expect.poll(() => presses(heardOf(others.soFar))).toBe(1);
    expect(players((await others.news(page)).others)).toEqual([VIDEO_FRAME]);
    await dragBlock(page, 2, 0);
    await expect(blocks(page).first().locator(".blk-text")).toHaveText("below");
    const line = await intoFirstLine(page);
    await expect(text(page)).toBeFocused();
    return { block, line };
  }

  /** The player has gone for the keyboard, and the reader has it where they had it, without another press. */
  async function writesOn(page: Page, others: Others, line: Locator): Promise<void> {
    await expect(text(page)).toBeFocused();
    await page.keyboard.type(" secret", { delay: 90 });
    expect(await keysHeard(page, others)).toBe("");
    await expect(line).toHaveText("below secret");
  }

  test("a player plays on while a block is dragged across it, and is closed if it takes the keyboard then", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, TAKES_WHEN_TOLD);
    const { block, line } = await dragged(page, others);
    // The browser has asked for it no second time: what was playing plays.
    expect(players((await others.news(page)).others)).toEqual([]);
    await expect(page.locator("iframe")).toHaveCount(1);
    await taken(page, others);
    await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(0);
    await writesOn(page, others, line);
  });

  test("a player that was loaded anew and takes the keyboard gives it back to the text", async ({
    page,
    context,
    browserName,
  }) => {
    const others = await playerOf(context, TAKES_WHEN_TOLD);
    const { block, line } = await dragged(page, others);
    await page.evaluate(ANEW);
    await taken(page, others);
    const isClosed = TAKES_ANEW[browserName] === true;
    if (isClosed) await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(isClosed ? 0 : 1);
    await writesOn(page, others, line);
  });

  test("a player that takes the keyboard from a reader who had it nowhere gives it to the text", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, TAKES_WHEN_TOLD);
    await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
    const line = await intoFirstLine(page);
    const block = shows(page, "embed");
    await ask(block, others);
    await pressOn(page, block);
    await expect.poll(() => presses(heardOf(others.soFar))).toBe(1);
    // A press beside everything: nothing of the page has the keyboard.
    const beside = await page.evaluate<[number, number] | null>(BESIDE);
    if (beside === null) throw new Error("Every place in the window takes the keyboard");
    await page.mouse.click(...beside);
    await expect(page.locator("body")).toBeFocused();
    await taken(page, others);
    await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(0);
    // Never nowhere: what they type next is in the text, where their caret was.
    await expect(text(page)).toBeFocused();
    await page.keyboard.type(" secret", { delay: 90 });
    expect(await keysHeard(page, others)).toBe("");
    await expect(line).toHaveText("above secret");
  });
}

/** The addresses of players among what was asked of other sites, without what a player said. */
const players = (asked: readonly string[]) => asked.filter((url) => !url.includes("/heard?"));

/** A page with a line and a video that its reader has asked for, and nothing else asked of its site. */
async function shown(page: Page, others: Others): Promise<Locator> {
  await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
  const block = shows(page, "embed");
  await ask(block, others);
  expect(players((await others.news(page)).others)).toEqual([VIDEO_FRAME]);
  return block;
}

/** The block is a card that says nothing of a keyboard, and the other site was asked for nothing since the look before. */
async function expectCard(page: Page, others: Others, block: Locator): Promise<void> {
  await expect(again(block)).toBeVisible();
  await expect(page.locator("iframe")).toHaveCount(0);
  await expect(block.getByText(TOOK_KEYBOARD)).toHaveCount(0);
  expect(players((await others.news(page)).others)).toEqual([]);
}

/**
 * A press shows a player for as long as its block is on the page. A block that went away and comes
 * back is a card: nobody who looks at it now has asked for it.
 */
function theBlockComesBack(): void {
  test("a player whose block a program takes away and writes again is a card", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, LISTENER);
    const block = await shown(page, others);
    await putBlocks(page, [{ line: "above" }]);
    await expect(page.locator("iframe")).toHaveCount(0);
    // The same block again, with the id and the address that it had.
    await putBlocks(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
    await expectCard(page, others, block);
  });

  test("a player whose block the reader deletes and brings back with an undo is a card", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, LISTENER);
    const block = await shown(page, others);
    // The reader selects the block of the player from the line above it, and deletes it.
    await page.locator(".blk-text").first().click();
    await page.keyboard.press("Escape");
    await page.keyboard.press("ArrowDown");
    await expect(blocks(page).nth(1)).toHaveClass(/is-selected/);
    await page.keyboard.press("Backspace");
    await expect(blocks(page)).toHaveCount(1);
    await expect(page.locator("iframe")).toHaveCount(0);
    await page.locator(".blk-text").first().click();
    await page.keyboard.press("ControlOrMeta+z");
    await expect(blocks(page)).toHaveCount(2);
    await expectCard(page, others, block);
  });
}

export function anew(): void {
  theKeyboardComesBack();
  theBlockComesBack();
}
