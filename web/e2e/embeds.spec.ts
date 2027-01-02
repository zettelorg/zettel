import { expect, test } from "@playwright/test";

import { openWith } from "./blocks-html-page.ts";
import { paste } from "./blocks-clipboard.ts";
import { blocks, openPage } from "./blocks-page.ts";
import { ana, Line } from "./coedit-page.ts";
import {
  card,
  DESCRIPTION,
  expectOwnPicture,
  MAP,
  Others,
  players,
  shows,
  Site,
  TITLE,
  VIDEO,
  VIDEO_FRAME,
} from "./embeds-page.ts";
import { newPerson, signIn } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";

/**
 * A link that is shown as what it leads to: a preview, which the server fetches and nobody's
 * browser, and the player of another site, which is loaded only for the reader who asks for it.
 */

const OWN_FILE = /^\/api\/workspaces\/[^/]+\/pages\/[^/]+\/files\/[^/?]+\?disposition=inline$/;

/** What a page sent to have the server fetch something. */
const fetches = (changes: readonly string[]) =>
  changes.filter((sent) => sent.endsWith("/link-previews"));

/** Makes the link with the caret a preview, as a person does: with the button under it. */
async function showAsPreview(page: Parameters<typeof openPage>[0]): Promise<void> {
  const bar = page.getByRole("toolbar", { name: "Link" });
  await bar.getByRole("button", { name: "Show as preview" }).click();
}

test("a link alone on its line becomes a card with what the server found, and the browser asks no other site", async ({
  page,
  context,
}) => {
  const site = await Site.open();
  try {
    const others = await Others.of(context);
    await openPage(page);
    const address = `${site.address}/trip`;
    await paste(page, "", address);
    await page.keyboard.press("ArrowLeft");
    await showAsPreview(page);
    const block = shows(page, "link_preview");
    await expect(block).toHaveCount(1);
    await expect(card(block).getByText(TITLE)).toBeVisible({ timeout: 30_000 });
    await expect(card(block).getByText(DESCRIPTION)).toBeVisible();
    // Whose server answered, as this server says it.
    await expect(card(block).getByText(new URL(address).hostname, { exact: true })).toBeVisible();
    // The card is the link, and opens in a tab that knows nothing of this one.
    await expect(card(block)).toHaveAttribute("href", address);
    await expect(card(block)).toHaveAttribute("target", "_blank");
    await expect(card(block)).toHaveAttribute("rel", "noopener noreferrer");
    await expect(block.getByText("Link preview")).toBeVisible();
    // The picture is a file of this server. The other site was asked by the server, and for the
    // page and its picture alone: not for the script or the picture that the page names besides.
    await expectOwnPicture(block, OWN_FILE);
    expect(site.paths).toEqual(["/trip", "/coast.png"]);
    // It was the server that asked, both times, and no browser. The page asked the server once.
    expect(site.heard.map(({ by }) => by)).toEqual(["Zettel link preview", "Zettel link preview"]);
    const first = await others.news(page);
    expect(first.others).toEqual([]);
    expect(fetches(first.changes)).toHaveLength(1);
    await expectAccessibleAtEverySize(page);

    // Whoever opens the page later has the card from this server: the page asks no other site, and
    // does not have the server fetch anything again.
    await page.reload();
    await expect(card(shows(page, "link_preview")).getByText(TITLE)).toBeVisible({
      timeout: 20_000,
    });
    await expectOwnPicture(shows(page, "link_preview"), OWN_FILE);
    const again = await others.news(page);
    expect(again.others).toEqual([]);
    expect(fetches(again.changes)).toEqual([]);
    expect(site.paths).toEqual(["/trip", "/coast.png"]);
  } finally {
    site.close();
  }
});

test("a preview that could not be fetched says so, and is still the link", async ({
  page,
  context,
}) => {
  const site = await Site.open();
  try {
    const others = await Others.of(context);
    await openPage(page);
    const address = `${site.address}/broken`;
    await paste(page, "", address);
    await page.keyboard.press("ArrowLeft");
    await showAsPreview(page);
    const block = shows(page, "link_preview");
    await expect(block.getByText("What this link leads to could not be fetched.")).toBeVisible({
      timeout: 60_000,
    });
    await expect(card(block)).toHaveAttribute("href", address);
    await expect(card(block)).toHaveText(address.replace("http://", ""));
    await expect(block.getByRole("button", { name: "Try again" })).toBeVisible();
    await expectAccessible(page);
    expect(site.paths).toContain("/broken");
    expect((await others.news(page)).others).toEqual([]);
  } finally {
    site.close();
  }
});

test("nothing of the other site is loaded until the reader asks, and then the one address that the table makes of the link", async ({
  page,
  context,
}) => {
  const others = await Others.of(context, players());
  await openWith(page, [
    { line: "above" },
    { shows: "embed", href: VIDEO },
    { shows: "embed", href: MAP },
    // No site of the table: the document cannot name a frame of its own.
    { shows: "embed", href: "https://example.org/embed/aqz-KE-bpKQ" },
  ]);
  const video = shows(page, "embed").first();
  const ask = video.getByRole("button", { name: "Show the video" });
  await expect(ask).toBeVisible();
  // What asking tells the other site is said before anything of it is loaded.
  await expect(
    video.getByText(
      "It is loaded from www.youtube-nocookie.com. YouTube then gets your internet address, and learns that you opened it on this server.",
    ),
  ).toBeVisible();
  await expect(page.getByText("This link cannot be shown here as an embed.")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Show the/ })).toHaveCount(2);
  await expectAccessibleAtEverySize(page);
  expect((await others.news(page)).others).toEqual([]);
  expect(page.frames()).toHaveLength(1);

  // By the keyboard: the block is chosen from the text, and Ctrl and Enter leads into it.
  await page.locator(".blk-text").first().click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(ask).toBeFocused();
  expect((await others.news(page)).others).toEqual([]);
  await page.keyboard.press("Enter");
  const frame = video.locator("iframe");
  await expect(frame.contentFrame().locator("#at")).toHaveText("/embed/aqz-KE-bpKQ");
  expect((await others.news(page)).others).toEqual([VIDEO_FRAME]);
  await expect(frame).toHaveAttribute("src", VIDEO_FRAME);
  await expect(frame).toHaveAttribute(
    "sandbox",
    "allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox",
  );
  await expect(frame).toHaveAttribute("allow", "fullscreen");
  await expect(frame).toHaveAttribute("referrerpolicy", "origin");
  await expect(frame).toHaveAttribute("loading", "lazy");
  await expect(frame).toHaveAttribute("title", "YouTube: www.youtube.com/watch?v=aqz-KE-bpKQ");
  // What it is and where it leads stays above the frame, in words of ours.
  await expect(video.getByText("YouTube", { exact: true })).toBeVisible();
  await expect(
    video.locator(".blk-shown-head").getByText("www.youtube.com/watch?v=aqz-KE-bpKQ"),
  ).toBeVisible();
  // The keyboard is in the room of the frame, which is ours, and never given to the frame by the page.
  // The Tab key leads into the player, through it, and out of it to what comes next on the page.
  await expect(
    video.getByRole("group", { name: "YouTube: www.youtube.com/watch?v=aqz-KE-bpKQ" }),
  ).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(frame.contentFrame().locator("#play")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "OpenStreetMap actions" })).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Shift+Tab");
  await expect(page.getByRole("button", { name: "YouTube actions" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
  await expectAccessible(page);

  // The reader takes it back, and the page is as it was.
  await page.getByRole("button", { name: "YouTube actions" }).click();
  await page.getByRole("menuitem", { name: "Stop showing the video" }).click();
  await expect(page.locator("iframe")).toHaveCount(0);
  await expect(ask).toBeVisible();

  // Nothing is remembered: the page that is opened again asks again.
  await ask.click();
  await expect(frame.contentFrame().locator("#at")).toHaveText("/embed/aqz-KE-bpKQ");
  await page.reload();
  await expect(
    shows(page, "embed")
      .first()
      .getByRole("button", { name: /^Show the/ }),
  ).toBeVisible({ timeout: 20_000 });
  // The one that was asked for before the page was opened again, and nothing since.
  expect((await others.news(page)).others).toEqual([VIDEO_FRAME]);
  await expect(page.locator("iframe")).toHaveCount(0);
  expect(page.frames()).toHaveLength(1);
});

test("the words of a link stay under what shows it, and are the link again", async ({ page }) => {
  const address = "https://example.org/plan";
  await openWith(page, [
    { line: "above" },
    { shows: "link_preview", href: address, words: "Our plan for June" },
  ]);
  const text = page.getByRole("textbox", { name: "Page text" });
  await expect(shows(page, "link_preview")).toHaveCount(1);
  await shows(page, "link_preview").getByRole("button", { name: "Link preview actions" }).click();
  await page.getByRole("menuitem", { name: "Show as link" }).click();
  await expect(shows(page, "link_preview")).toHaveCount(0);
  const link = text.locator("a[href]");
  await expect(link).toHaveCount(1);
  await expect(link).toHaveText("Our plan for June");
  await expect(link).toHaveAttribute("href", address);
});

test("a copy of an embed asks its reader anew", async ({ page, context }) => {
  const others = await Others.of(context, players());
  await openWith(page, [{ line: "above" }, { shows: "embed", href: VIDEO }]);
  const all = shows(page, "embed");
  await all.first().getByRole("button", { name: "Show the video" }).click();
  await expect(all.first().locator("iframe")).toHaveCount(1);
  await page.locator(".blk-text").first().click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ControlOrMeta+d");
  await expect(all).toHaveCount(2);
  await expect(page.locator("iframe")).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Show the video" })).toHaveCount(1);
  expect((await others.news(page)).others).toEqual([VIDEO_FRAME]);
});

test("two people who turn one line into a preview at once leave one block, and each reader asks for a player alone", async ({
  page,
  browser,
  context,
}) => {
  const site = await Site.open();
  try {
    await Others.of(context, players());
    await openWith(page, [{ shows: "embed", href: VIDEO }, { line: "" }]);
    // Ana in another browser, whose connection to the text the test can break.
    const other = await newPerson(browser);
    const line = await Line.to(other);
    const others = await Others.of(other.context(), players());
    await signIn(other, ana);
    await other.goto(page.url());
    await expect(shows(other, "embed")).toHaveCount(1, { timeout: 20_000 });

    // The first browser asks for the player. Nothing of that is in the page, so the other shows none.
    await shows(page, "embed").getByRole("button", { name: "Show the video" }).click();
    await expect(page.locator("iframe")).toHaveCount(1);

    // Both have the caret in the same link. Neither knows of the other's press: one is cut off meanwhile.
    const address = `${site.address}/trip`;
    await blocks(page).nth(1).locator(".blk-text").click();
    await paste(page, "", address);
    await page.keyboard.press("ArrowLeft");
    await expect(blocks(other).nth(1).locator(".blk-text a")).toHaveText(address);
    await blocks(other).nth(1).locator(".blk-text a").click();
    await expect(other.getByRole("toolbar", { name: "Link" })).toBeVisible();
    await line.break();
    await showAsPreview(other);
    await expect(shows(other, "link_preview")).toHaveCount(1);
    await showAsPreview(page);
    await expect(shows(page, "link_preview")).toHaveCount(1);
    await line.mend();
    for (const tab of [page, other]) {
      await expect(card(shows(tab, "link_preview")).getByText(TITLE)).toBeVisible({
        timeout: 30_000,
      });
      await expect(shows(tab, "link_preview")).toHaveCount(1);
      await expect(blocks(tab)).toHaveCount(2);
      // The line is there once, with the link that it was.
      await expect(blocks(tab).nth(1).locator(".blk-text")).toHaveText(address);
    }
    // What was written since has reached the other browser, and the player has not.
    await blocks(page).nth(1).locator(".blk-text").click();
    await page.keyboard.press("End");
    await page.keyboard.press("Enter");
    await page.keyboard.type("after");
    await expect(blocks(other).nth(2)).toHaveText("after");
    await expect(other.locator("iframe")).toHaveCount(0);
    await expect(
      shows(other, "embed").getByRole("button", { name: "Show the video" }),
    ).toBeVisible();
    expect((await others.news(other)).others).toEqual([]);
    await other.context().close();
  } finally {
    site.close();
  }
});
