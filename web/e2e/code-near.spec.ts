import { expect, type Page, test } from "@playwright/test";

import { link, visitor, write } from "./public-links-page.ts";
import { claim } from "./support/app.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const BLOCKS = 40;

const code = (at: number) => {
  const lines = Array.from({ length: 30 }, (_, n) => `const row${n} = ${at};`);
  return ["```js", `// Block ${at}`, ...lines, "```"].join("\n");
};

/** Only what is near the screen has colours, and the rest gets them as somebody comes by. */
async function coloursAsItIsRead(page: Page, blocks: string) {
  const piecesOf = (at: number) => page.locator(blocks).nth(at).locator("code [class^=tok-]");
  await expect(piecesOf(0).first()).toBeVisible();
  await expect(piecesOf(1).first()).toBeAttached();
  await expect(piecesOf(BLOCKS - 1)).toHaveCount(0);
  await page
    .locator(blocks)
    .nth(BLOCKS - 1)
    .scrollIntoViewIfNeeded();
  await expect(piecesOf(BLOCKS - 1).first()).toBeVisible();
  // Nobody has stayed in the middle for long enough, or at all.
  await expect(piecesOf(BLOCKS / 2)).toHaveCount(0);
  await expect(piecesOf(0).first()).toBeAttached();
}

test("code gets its colours near the screen, for its writer and for a visitor", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const id = await makePage(page, "Code", space);
  const text = Array.from({ length: BLOCKS }, (_, at) => code(at)).join("\n\n");
  await write(page, id, text);
  await page.goto(pageAddress(id));
  await coloursAsItIsRead(page, '[data-block="codeBlock"]');
  const { address } = await link(page, id, "page");
  const theirs = await visitor(browser);
  await theirs.page.goto(address);
  await coloursAsItIsRead(theirs.page, ".rb-code");
  await theirs.page.context().close();
});
