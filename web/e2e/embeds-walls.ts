import { type BrowserContext, expect, type Page, test } from "@playwright/test";

import { openWith } from "./blocks-html-page.ts";
import { Others, shows, VIDEO, VIDEO_FRAME } from "./embeds-page.ts";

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
<a id="tab" href="${SITE}/in-a-tab" target="_blank" rel="opener">a new tab</a>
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
const standInForAll = (context: BrowserContext): Promise<Others> =>
  Others.of(context, (url) => (url.href === VIDEO_FRAME ? LEAVER : ARRIVED));

const player = (page: Page) => shows(page, "embed").locator("iframe").contentFrame();

/** A page with the player shown: its address, and what its browser asks of other sites. */
interface Shown {
  page: Page;
  address: string;
  others: Others;
}

async function shown(page: Page, context: BrowserContext): Promise<Shown> {
  const others = await standInForAll(context);
  await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
  await ask({ page, others });
  return { page, address: page.url(), others };
}

/** Asks for the player, which is the one address that is asked of another site for it. */
async function ask({ page, others }: Pick<Shown, "page" | "others">): Promise<void> {
  await shows(page, "embed").getByRole("button", { name: "Show the video" }).click();
  await expect(player(page).locator("#at")).toHaveText(new URL(VIDEO_FRAME).pathname);
  expect((await others.news(page)).others).toEqual([VIDEO_FRAME]);
}

/** Takes the player away and asks for it anew: an engine may leave nothing of a frame that tried to leave. */
async function askAgain(tab: Shown): Promise<void> {
  const { page } = tab;
  await page.getByRole("button", { name: "YouTube actions" }).click();
  await page.getByRole("menuitem", { name: "Stop showing the video" }).click();
  await expect(page.locator("iframe")).toHaveCount(0);
  await ask(tab);
}

/**
 * Fails if the player has left for another page, or has sent its tab to one. Whoever leaves asks a
 * server for the page that it leaves for, so no page but those of `opened`, which a player may
 * open in tabs of their own, was asked for, and the tab is where it was.
 */
async function expectNowhere(
  { page, address, others }: Shown,
  opened: string[] = [],
): Promise<void> {
  expect((await others.news(page, "tab")).others).toEqual(opened);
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
    const tab = await shown(page, context);
    for (const way of ["#path", "#script", "#away", "#send"]) {
      await player(page).locator(way).click();
      await expectNowhere(tab);
      await askAgain(tab);
    }
    expect(context.pages()).toHaveLength(1);
  });
}

/**
 * What each engine does today with a link of a player that asks for the whole tab. None lets it
 * have the tab. WebKit opens the link in a tab of its own instead, as it does one that asks for a
 * new tab, and the others do nothing.
 */
const LINK_FOR_THE_TAB: Record<string, "a tab of its own" | "nothing"> = {
  chromium: "nothing",
  firefox: "nothing",
  webkit: "a tab of its own",
};

function theTabStays(): void {
  test("a player cannot take the tab of the page, by a link, by a script, or from a tab that it opens", async ({
    page,
    context,
    browserName,
  }) => {
    const tab = await shown(page, context);
    await player(page).locator("#up").click();
    await expectNowhere(tab);
    // A link of a player opens in a tab of its own, which is what a reader expects of one. That tab
    // is another site's, knows nothing of this one, and cannot move it.
    const opens = [
      ["#tab", "/in-a-tab"],
      ["#open", "/opened"],
    ];
    if (LINK_FOR_THE_TAB[browserName] === "a tab of its own") opens.push(["#top", "/top"]);
    else {
      await player(page).locator("#top").click();
      await expectNowhere(tab);
    }
    for (const [way = "", path = ""] of opens) {
      const opening = context.waitForEvent("page");
      await player(page).locator(way).click();
      const opened = await opening;
      await expect(opened.locator("#arrived")).toBeVisible();
      await expectNowhere(tab, [`${SITE}${path}`]);
      await opened.close();
    }
    expect(context.pages()).toHaveLength(1);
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
