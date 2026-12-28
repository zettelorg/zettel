import { type BrowserContext, expect, type Page, test } from "@playwright/test";

import { openWith } from "./blocks-html-page.ts";
import { settle, shows, VIDEO, VIDEO_FRAME } from "./embeds-page.ts";

/**
 * What holds the frame of another site once its reader has asked for it: the policy of the page
 * and the sandbox of the frame, as the server and the app really send them. The player is a page
 * of this test that tries to leave in every way it has. Each engine holds it in its own way, so the
 * tests run in each: `embeds-walls.spec.ts`, `…-firefox` and `…-webkit`. What a site does with a
 * redirect of its own cannot be played here, and is in `scripts/dev/frame-lab`.
 */

const SITE = new URL(VIDEO_FRAME).origin;

/** A player that offers every way out of its frame, each behind something to press. */
const LEAVER = `<!doctype html><title>A player</title><p id="at"></p>
<a id="path" href="/another-path">another path</a>
<a id="away" href="https://example.org/away">another site</a>
<a id="top" href="${SITE}/top" target="_top">the tab</a>
<a id="tab" href="${SITE}/in-a-tab" target="_blank">a new tab</a>
<form action="/form" method="post"><button id="send">send</button></form>
<button id="script" onclick="location.href = '/by-script'">a script</button>
<button id="up" onclick="try { top.location.href = '${SITE}/top-by-script' } catch (error) { this.dataset.refused = error.name }">up</button>
<button id="open" onclick="window.open('${SITE}/opened')">open</button>
<script>document.getElementById("at").textContent = location.pathname</script>`;

/** Any other page of any site. In a tab of its own it tries to take the tab that it came from. */
const ARRIVED = `<!doctype html><title>Arrived</title><p id="arrived"></p>
<script>
  document.getElementById("arrived").textContent = location.href;
  try { if (window.opener) window.opener.top.location.href = "https://example.org/taken"; } catch (error) { document.title = "Refused" }
</script>`;

/** Answers for every other site: the frame of the video is the player, and all else has arrived. */
async function standInForAll(context: BrowserContext): Promise<void> {
  await context.route(/^https:\/\//, (route) =>
    route.fulfill({
      contentType: "text/html",
      body: route.request().url() === VIDEO_FRAME ? LEAVER : ARRIVED,
    }),
  );
}

const player = (page: Page) => shows(page, "embed").locator("iframe").contentFrame();

/** A page with the player shown, and its address. */
async function shown(page: Page, context: BrowserContext): Promise<string> {
  await standInForAll(context);
  await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
  await ask(page);
  return page.url();
}

async function ask(page: Page): Promise<void> {
  await shows(page, "embed").getByRole("button", { name: "Show the video" }).click();
  await expect(player(page).locator("#at")).toHaveText(new URL(VIDEO_FRAME).pathname);
}

/** Takes the player away and asks for it anew: an engine may leave nothing of a frame that tried to leave. */
async function askAgain(page: Page): Promise<void> {
  await page.getByRole("button", { name: "YouTube actions" }).click();
  await page.getByRole("menuitem", { name: "Stop showing the video" }).click();
  await expect(page.locator("iframe")).toHaveCount(0);
  await ask(page);
}

/** Fails if any frame of the page shows a page that the player has left for. */
async function expectNowhere(page: Page, address: string): Promise<void> {
  await settle(page);
  expect(page.url()).toBe(address);
  await expect(page.getByRole("textbox", { name: "Page text" })).toBeVisible();
  for (const frame of page.frames()) {
    await expect(frame.locator("#arrived")).toHaveCount(0);
  }
}

function itStays(): void {
  test("a player cannot go to another path of its site, to another site, or send a form", async ({
    page,
    context,
  }) => {
    const address = await shown(page, context);
    for (const way of ["#path", "#script", "#away", "#send"]) {
      await player(page).locator(way).click();
      await expectNowhere(page, address);
      await askAgain(page);
    }
    expect(context.pages()).toHaveLength(1);
  });
}

function theTabStays(): void {
  test("a player cannot take the tab of the page, by a link, by a script, or from a tab that it opens", async ({
    page,
    context,
  }) => {
    const address = await shown(page, context);
    for (const way of ["#top", "#up"]) {
      await player(page).locator(way).click();
      await expectNowhere(page, address);
    }
    // A link of a player opens in a tab of its own, which is what a reader expects of one. That tab
    // is another site's, knows nothing of this one, and cannot move it.
    for (const way of ["#tab", "#open"]) {
      const opening = context.waitForEvent("page");
      await player(page).locator(way).click();
      const opened = await opening;
      await expect(opened.locator("#arrived")).toBeVisible();
      await expectNowhere(page, address);
      await opened.close();
    }
    // The player is still what it was, and the page still works.
    await expect(player(page).locator("#at")).toHaveText(new URL(VIDEO_FRAME).pathname);
    await page.locator(".blk-text").first().click();
    await page.keyboard.type(" still");
    await expect(page.locator(".blk-text").first()).toHaveText("above still");
  });
}

export function walls(): void {
  itStays();
  theTabStays();
}
