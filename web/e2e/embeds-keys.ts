import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";

import { openWith, putBlocks } from "./blocks-html-page.ts";
import { openAnother, openPage } from "./blocks-page.ts";
import { elsewhere, settle, shows, VIDEO, VIDEO_FRAME } from "./embeds-page.ts";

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

/** Answers for the site of the player with `body`, and keeps what the player says that it heard. */
async function playerOf(context: BrowserContext, body: string): Promise<string[]> {
  const heard: string[] = [];
  await context.route(/^https:\/\//, (route) => {
    const { pathname, search } = new URL(route.request().url());
    if (pathname !== "/heard") return route.fulfill({ contentType: "text/html", body });
    heard.push(decodeURIComponent(search.slice(1)));
    return route.fulfill({ contentType: "text/plain", body: "" });
  });
  return heard;
}

const keys = (heard: readonly string[]) => heard.filter((what) => what.length === 1).join("");
const presses = (heard: readonly string[]) => heard.filter((what) => what === "<press>").length;

/** A page with a line and a video that its reader has asked for, once the player is there. */
async function shown(page: Page, heard: readonly string[]): Promise<Locator> {
  await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
  const block = shows(page, "embed");
  await block.getByRole("button", { name: "Show the video" }).click();
  await expect.poll(() => heard).toContain("<here>");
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
    const heard = await playerOf(context, STEALER);
    const block = await shown(page, heard);
    await page.locator(".blk-text").first().click();
    const isClosed = TAKES_UNPRESSED[browserName] === true;
    if (isClosed) await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    await expect(await typeAbove(page)).toHaveText("above secret");
    await settle(page);
    expect(keys(heard)).toBe("");
    await expect(page.locator("iframe")).toHaveCount(isClosed ? 0 : 1);
  });

  test("a player that the reader pressed takes the keyboard from the text once, and is closed", async ({
    page,
    context,
  }) => {
    const heard = await playerOf(context, STEALER);
    const block = await shown(page, heard);
    // The press that asked for the player put the reader into it: this one is the player's.
    await pressOn(page, block);
    await expect.poll(() => presses(heard)).toBe(1);
    await page.locator(".blk-text").first().click();
    await expect(block.getByText(TOOK_KEYBOARD)).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(0);
    // The keyboard is where the reader put it, without another press.
    await expect(await typeAbove(page)).toHaveText("above secret");
    await settle(page);
    expect(keys(heard)).toBe("");
    await expect(block.getByRole("button", { name: "Show the video" })).toBeVisible();
  });
}

function theReaderGoesIn(): void {
  test("a reader who was in the text goes into a player with one press of ours, or with the Tab key", async ({
    page,
    context,
  }) => {
    const heard = await playerOf(context, LISTENER);
    const block = await shown(page, heard);
    await pressOn(page, block);
    await expect.poll(() => presses(heard)).toBe(1);
    await page.locator(".blk-text").first().click();
    await expect(await typeAbove(page)).toHaveText("above secret");
    // The first press says that they mean the player, and the player gets the ones after it.
    await pressOn(page, block);
    await expect(block.getByRole("group", { name: /^YouTube/ })).toBeFocused();
    expect(presses(heard)).toBe(1);
    await pressOn(page, block);
    await expect.poll(() => presses(heard)).toBe(2);
    await page.keyboard.type("k");
    await expect.poll(() => keys(heard)).toBe("k");
    // From the menu of the block the Tab key leads into the player, and it stays.
    await page.locator(".blk-text").first().click();
    await block.getByRole("button", { name: "YouTube actions" }).focus();
    await page.keyboard.press("Tab");
    await page.keyboard.type("j");
    await expect.poll(() => keys(heard)).toBe("kj");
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
    const heard = await playerOf(context, GOES_BACK);
    await openPage(page);
    await page.keyboard.type("the page before");
    const before = page.url();
    await openAnother(page);
    await putBlocks(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
    const address = page.url();
    expect(address).not.toBe(before);
    await shows(page, "embed").getByRole("button", { name: "Show the video" }).click();
    await expect.poll(() => heard).toContain("<back>");
    if (GOES[browserName] === "back") {
      await expect(page).toHaveURL(before);
      // The reader's own step forward leads to the page again, where the player has to be asked for anew.
      await page.goForward();
      await expect(page).toHaveURL(address);
      const again = shows(page, "embed").getByRole("button", { name: "Show the video" });
      await expect(again).toBeVisible();
    } else {
      await settle(page);
      expect(page.url()).toBe(address);
    }
  });
}

function thePress(): void {
  test("a press is for the address that was pressed: another one that somebody writes there is asked for anew", async ({
    page,
    context,
  }) => {
    const asked = elsewhere(page);
    const heard = await playerOf(context, LISTENER);
    await shown(page, heard);
    // Somebody else, or a program, writes another video into the same block.
    const other = "https://www.youtube.com/watch?v=bbbbbbbbbbb";
    await putBlocks(page, [{ line: "above" }, { shows: "embed", href: other }]);
    const again = shows(page, "embed").getByRole("button", { name: "Show the video" });
    await expect(again).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(0);
    await settle(page);
    expect(asked().filter((url) => !url.includes("/heard?"))).toEqual([VIDEO_FRAME]);
  });
}

export function keysAndHistory(): void {
  theTextKeepsItsKeys();
  theReaderGoesIn();
  theHistory();
  thePress();
}
