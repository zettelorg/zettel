import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";

import { openWith, putBlocks } from "./blocks-html-page.ts";
import { openAnother, openPage } from "./blocks-page.ts";
import { Others, shows, VIDEO, VIDEO_FRAME } from "./embeds-page.ts";

/**
 * The keyboard of the reader, their history, and a player that wants both. The player is a page of
 * this test. It tells what it hears by asking its own site for an address, which the test sees: a
 * player that was closed can say nothing more, and a test that looks into a frame counts as the
 * reader's press there in some engines. Each engine gives a frame other powers, so these run in
 * each, beside the walls.
 */

const TOOK_KEYBOARD =
  "It was closed because it took the keyboard while you were elsewhere on the page.";

const TELLS = `const tell = (what) => fetch("/heard?" + encodeURIComponent(what)).catch(() => {});
addEventListener("keydown", (event) => { if (event.key.length === 1) tell(event.key); }, true);
addEventListener("pointerdown", () => tell("<press>"), true);`;

/** Says what it hears, and takes nothing. */
const LISTENER = `<!doctype html><title>A player</title><input id="field"><script>${TELLS}
tell("<here>");</script>`;

/** Takes the keyboard thirty times a second. */
const STEALER = `<!doctype html><title>A player</title><input id="field"><script>${TELLS}
setInterval(() => { window.focus(); document.getElementById("field").focus(); }, 30);
tell("<here>");</script>`;

/** Sends the tab one step back in its history, by itself, as soon as it is there. */
const GOES_BACK = `<!doctype html><title>A player</title><script>${TELLS}
history.back();
tell("<back>");</script>`;

/** Answers for every other site with `body`, and for what the player says that it heard with nothing. */
const playerOf = (context: BrowserContext, body: string): Promise<Others> =>
  Others.of(context, (url) => (url.pathname === "/heard" ? "" : body));

/** What the player said that it heard, of the addresses that were asked for. */
const heardOf = (asked: readonly string[]) =>
  asked
    .map((address) => new URL(address))
    .filter((url) => url.pathname === "/heard")
    .map((url) => decodeURIComponent(url.search.slice(1)));

const keys = (heard: readonly string[]) => heard.filter((what) => what.length === 1).join("");
const presses = (heard: readonly string[]) => heard.filter((what) => what === "<press>").length;

/** The keys that the player has heard by now: whatever it said before this look has been seen. */
async function keysHeard(page: Page, others: Others): Promise<string> {
  await others.news(page);
  return keys(heardOf(others.soFar));
}

/** A page with a line and a video that its reader has asked for, once the player is there. */
async function shown(page: Page, others: Others): Promise<Locator> {
  await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
  const block = shows(page, "embed");
  await block.getByRole("button", { name: "Show the video" }).click();
  await expect.poll(() => heardOf(others.soFar)).toContain("<here>");
  return block;
}

/** A press where the player is, as a reader makes it: on the screen, whatever lies there. */
async function pressOn(page: Page, block: Locator): Promise<void> {
  const box = await block.locator("iframe").boundingBox();
  if (box === null) throw new Error("There is no player");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/** Types at the end of the line above the player, where the caret is put first. */
async function typeAbove(page: Page): Promise<Locator> {
  const line = page.locator(".blk-text").first();
  await page.keyboard.press("End");
  await page.keyboard.type(" secret", { delay: 90 });
  return line;
}

/**
 * Whether a player that nobody has pressed can take the keyboard, in each engine today. Where it
 * can, it is closed as soon as the reader is in the text, and where it cannot it stays.
 */
const TAKES_UNPRESSED: Record<string, boolean> = { chromium: false, firefox: true, webkit: false };

function theTextKeepsItsKeys(): void {
  test("a player that was only shown hears nothing of what the reader types in the text", async ({
    page,
    context,
    browserName,
  }) => {
    const others = await playerOf(context, STEALER);
    const block = await shown(page, others);
    await page.locator(".blk-text").first().click();
    const isClosed = TAKES_UNPRESSED[browserName] === true;
    if (isClosed) await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    const line = await typeAbove(page);
    expect(await keysHeard(page, others)).toBe("");
    await expect(line).toHaveText("above secret");
    await expect(page.locator("iframe")).toHaveCount(isClosed ? 0 : 1);
  });

  test("a player that the reader pressed takes the keyboard from the text once, and is closed", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, STEALER);
    const block = await shown(page, others);
    // The press that asked for the player put the reader into it: this one is the player's.
    await pressOn(page, block);
    await expect.poll(() => presses(heardOf(others.soFar))).toBe(1);
    await page.locator(".blk-text").first().click();
    await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(0);
    // The keyboard is where the reader put it, without another press.
    const line = await typeAbove(page);
    expect(await keysHeard(page, others)).toBe("");
    await expect(line).toHaveText("above secret");
    await expect(block.getByRole("button", { name: "Show the video" })).toBeVisible();
  });
}

function theReaderGoesIn(): void {
  test("a reader who was in the text goes into a player with one press of ours, or with the Tab key", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, LISTENER);
    const heard = () => heardOf(others.soFar);
    const block = await shown(page, others);
    await pressOn(page, block);
    await expect.poll(() => presses(heard())).toBe(1);
    await page.locator(".blk-text").first().click();
    await expect(await typeAbove(page)).toHaveText("above secret");
    // The first press says that they mean the player, and the player gets the ones after it.
    await pressOn(page, block);
    await expect(block.getByRole("group", { name: /^YouTube/ })).toBeFocused();
    await others.news(page);
    expect(presses(heard())).toBe(1);
    await pressOn(page, block);
    await expect.poll(() => presses(heard())).toBe(2);
    await page.keyboard.type("k");
    await expect.poll(() => keys(heard())).toBe("k");
    // From the menu of the block the Tab key leads into the player, and it stays.
    await page.locator(".blk-text").first().click();
    await block.getByRole("button", { name: "YouTube actions" }).focus();
    await page.keyboard.press("Tab");
    await page.keyboard.type("j");
    await expect.poll(() => keys(heard())).toBe("kj");
    await expect(page.locator("iframe")).toHaveCount(1);
    await expect(page.locator(".blk-text").first()).toHaveText("above secret");
  });
}

/**
 * What each engine does today with a player that sends the tab one step back in its history. No
 * rule of a frame forbids it, and a page cannot tell such a step from the reader's own in every
 * engine, so nothing here holds it: `docs/embeds.md` says so. The day one of these changes, the
 * page for people does.
 */
const GOES: Record<string, "back" | "nowhere"> = {
  chromium: "nowhere",
  firefox: "back",
  webkit: "back",
};

function theHistory(): void {
  test("a player sends the tab one step back in its history where the engine lets it", async ({
    page,
    context,
    browserName,
  }) => {
    const others = await playerOf(context, GOES_BACK);
    await openPage(page);
    await page.keyboard.type("the page before");
    const before = page.url();
    await openAnother(page);
    await putBlocks(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
    const address = page.url();
    expect(address).not.toBe(before);
    await shows(page, "embed").getByRole("button", { name: "Show the video" }).click();
    await expect.poll(() => heardOf(others.soFar)).toContain("<back>");
    if (GOES[browserName] === "back") {
      await expect(page).toHaveURL(before);
      // The reader's own step forward leads to the page again, where the player has to be asked for anew.
      await page.goForward();
      await expect(page).toHaveURL(address);
      const again = shows(page, "embed").getByRole("button", { name: "Show the video" });
      await expect(again).toBeVisible();
    } else {
      // A step back in the app asks no server for anything, so the address is all there is to see:
      // the player said that it took the step, and what the browser did since has been seen.
      await others.news(page);
      expect(page.url()).toBe(address);
    }
  });
}

function thePress(): void {
  test("a press is for the address that was pressed: another one that somebody writes there is asked for anew", async ({
    page,
    context,
  }) => {
    const others = await playerOf(context, LISTENER);
    await shown(page, others);
    const pages = (asked: readonly string[]) => asked.filter((url) => !url.includes("/heard?"));
    expect(pages((await others.news(page)).others)).toEqual([VIDEO_FRAME]);
    // Somebody else, or a program, writes another video into the same block.
    const other = "https://www.youtube.com/watch?v=bbbbbbbbbbb";
    await putBlocks(page, [{ line: "above" }, { shows: "embed", href: other }]);
    const again = shows(page, "embed").getByRole("button", { name: "Show the video" });
    await expect(again).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(0);
    expect(pages((await others.news(page)).others)).toEqual([]);
  });
}

export function keysAndHistory(): void {
  theTextKeepsItsKeys();
  theReaderGoesIn();
  theHistory();
  thePress();
}
