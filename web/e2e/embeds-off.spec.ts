import { expect, test } from "@playwright/test";

import { openWith } from "./blocks-html-page.ts";
import { paste } from "./blocks-clipboard.ts";
import { blocks, menu } from "./blocks-page.ts";
import { Others, shows, VIDEO } from "./embeds-page.ts";
import { fetchAs } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";

/** A server whose operator shows no player of another site (`ZETTEL_EMBEDS=off`). */

test("an embed is its link where the server shows none, says so, and is offered nowhere", async ({
  page,
  context,
}) => {
  const others = await Others.of(context);
  await openWith(page, [{ shows: "embed", href: VIDEO }, { line: "" }]);
  const block = shows(page, "embed");
  await expect(block.getByText("Embeds are turned off on this server.")).toBeVisible();
  // The line is the link, and works as every link does.
  await expect(block.locator(".blk-text a")).toBeVisible();
  await expect(block.locator(".blk-text a")).toHaveAttribute("href", VIDEO);
  await expect(page.getByRole("button", { name: /^Show the/ })).toHaveCount(0);
  await expect(page.locator("iframe")).toHaveCount(0);
  await expectAccessibleAtEverySize(page);

  // Neither the menu of blocks nor the bar under a link offers what the server does not show.
  await blocks(page).nth(1).locator(".blk-text").click();
  await page.keyboard.type("/embed");
  // The menu is there, with the one block that the word still finds.
  await expect(menu(page).getByRole("option", { name: /^HTML/ })).toBeVisible();
  await expect(menu(page).getByRole("option", { name: /^Embed/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Enter");
  await paste(page, "", VIDEO);
  await page.keyboard.press("ArrowLeft");
  const bar = page.getByRole("toolbar", { name: "Link" });
  await expect(bar.getByRole("button", { name: "Show as preview" })).toBeVisible();
  await expect(bar.getByRole("button", { name: "Show as embed" })).toHaveCount(0);

  // The policy of the page allows no frame of another site at all.
  const answer = await fetchAs(page, "/");
  const policy = answer.headers()["content-security-policy"] ?? "";
  expect(policy).toContain("frame-src");
  expect(policy).not.toMatch(/youtube|vimeo|openstreetmap|loom|spotify/);
  // The policy lets the page show no frame of another site, so a request is all that it could make.
  expect((await others.news(page, "request")).others).toEqual([]);
  expect(page.frames()).toHaveLength(1);
});
