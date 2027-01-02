import { expect, test } from "@playwright/test";

import { openPage } from "./blocks-page.ts";
import { DESCRIPTION, Others, Site, TITLE, VIDEO } from "./embeds-page.ts";
import { link, visitor, write } from "./public-links-page.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { pageIdOf } from "./support/pages.ts";

const SHARED_FILE = /^\/api\/shared\/[^/]+\/pages\/[^/]+\/files\/[^/?]+\?disposition=inline$/;

test("a visitor has the card that the server had already, a player after a press of their own, and starts nothing", async ({
  page,
  browser,
}) => {
  const site = await Site.open();
  try {
    await openPage(page);
    const address = `${site.address}/trip`;
    // As a program writes them: a link alone on its line, with the word that says how it is shown.
    await write(
      page,
      pageIdOf(page),
      [`Above`, `[${address}](${address} "preview")`, `[${VIDEO}](${VIDEO} "embed")`].join("\n\n"),
    );
    const member = page.locator('.ProseMirror > .blk[data-shows="link_preview"]');
    await expect(member).toHaveCount(1);
    await member.getByRole("button", { name: "Fetch preview" }).click();
    await expect(member.locator("a.link-card").getByText(TITLE)).toBeVisible({ timeout: 30_000 });
    expect(site.paths).toEqual(["/trip", "/coast.png"]);
    const made = await link(page, pageIdOf(page), "page");
    // The member leaves the page, so nobody has it open.
    await page.goto("/w/family/settings/links");
    await expect(page.getByRole("heading", { name: "Public links" })).toBeVisible();

    const { page: theirs, asked } = await visitor(browser);
    const others = await Others.of(theirs.context());
    await theirs.goto(made.address);
    const text = theirs.getByRole("main");
    // A visitor reads what is settled, which a page that is open becomes a moment after it was written.
    await expect(async () => {
      await theirs.reload();
      await expect(text.getByText(TITLE)).toBeVisible({ timeout: 2_000 });
    }).toPass({ timeout: 40_000 });
    const card = text.locator("a.link-card");
    await expect(card.getByText(DESCRIPTION)).toBeVisible();
    await expect(card).toHaveAttribute("href", address);
    await expect(card).toHaveAttribute("target", "_blank");
    await expect(card).toHaveAttribute("rel", "noopener noreferrer nofollow");
    // The picture is the file that this server has, by the visitor's own link.
    const picture = card.locator("img");
    await expect(picture).toHaveAttribute("src", SHARED_FILE);
    await expect(picture).toHaveJSProperty("complete", true);
    await expect(picture).toHaveJSProperty("naturalWidth", 2);
    // A player is a card of ours: nothing of the other site is loaded before the visitor asks for it.
    const show = text.getByRole("button", { name: "Show the video" });
    await expect(show).toBeVisible();
    await expect(text.getByRole("link", { name: /^Open link/ })).toHaveAttribute("href", VIDEO);
    await expect(theirs.locator("iframe")).toHaveCount(0);
    await expect(theirs.getByRole("button", { name: /preview/i })).toHaveCount(0);
    await expectAccessibleAtEverySize(theirs);
    // The visitor's browser asked this server alone and sent it nothing: it cannot have had anything fetched.
    expect(await others.news(theirs)).toEqual({ others: [], changes: [] });
    expect(theirs.frames()).toHaveLength(1);
    expect(site.paths).toEqual(["/trip", "/coast.png"]);
    await show.click();
    const frame = theirs.locator("iframe");
    await expect(frame).toHaveCount(1);
    await expect.poll(async () => (await others.news(theirs)).others.length).toBeGreaterThan(0);
    await text.getByRole("button", { name: "Stop showing the video" }).click();
    expect(asked.filter((url) => /\/assets\/(?:small|forms)-/.test(url))).toEqual([]);
    await expect(frame).toHaveCount(0);
    await theirs.context().close();
  } finally {
    site.close();
  }
});
