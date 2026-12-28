import { expect, test } from "@playwright/test";

import { openPage } from "./blocks-page.ts";
import { DESCRIPTION, settle, Site, TITLE, VIDEO } from "./embeds-page.ts";
import { P, path, visitor, write } from "./public-links-page.ts";
import { call, ORIGIN, pathOf, read } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { pageIdOf } from "./support/pages.ts";

const SHARED_FILE = /^\/api\/shared\/[^/]+\/pages\/[^/]+\/files\/[^/?]+\?disposition=inline$/;

test("a visitor has the card that the server had already, an embed as its link, and starts nothing", async ({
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
    const made = await call(page, `POST ${P}/public-link`, {
      path: await path(page, pageIdOf(page)),
      body: { shows: "page", ends_at: null },
    });
    expect(made.status, JSON.stringify(made.body)).toBe(201);
    // The member leaves the page, so nobody has it open.
    await page.goto("/w/family/settings/links");
    await expect(page.getByRole("heading", { name: "Public links" })).toBeVisible();

    const { page: theirs, asked } = await visitor(browser);
    const sent: string[] = [];
    theirs.on("request", (request) => {
      if (request.method() !== "GET") sent.push(`${request.method()} ${request.url()}`);
    });
    await theirs.goto(pathOf(read(made.body, "address")));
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
    // A player is its link, and no frame: nothing of the other site is loaded, or can be asked for.
    await expect(text.getByRole("link", { name: VIDEO })).toHaveAttribute("href", VIDEO);
    await expect(theirs.locator("iframe")).toHaveCount(0);
    await expect(theirs.getByRole("button", { name: /^Show the|preview/i })).toHaveCount(0);
    await expectAccessibleAtEverySize(theirs);
    await settle(theirs);
    expect(theirs.frames()).toHaveLength(1);
    // The visitor's browser asked this server alone, changed nothing, and the server fetched nothing for it.
    expect(asked.filter((url) => !url.startsWith(`${ORIGIN}/`))).toEqual([]);
    expect(sent).toEqual([]);
    expect(site.paths).toEqual(["/trip", "/coast.png"]);
    await theirs.context().close();
  } finally {
    site.close();
  }
});
