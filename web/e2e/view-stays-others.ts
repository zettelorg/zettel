import { expect, type Page } from "@playwright/test";

import { upload } from "./public-links-page.ts";
import { call, workspaceId } from "./support/app.ts";
import { pageIdOf } from "./support/pages.ts";
import type { Deed } from "./view-stays-deeds.ts";
import { note, picture, text } from "./view-stays-page.ts";

/** What somebody else does to the page meanwhile, for `view-stays-deeds.ts`. */

export const line = (name: string) => (page: Page) =>
  text(page).getByText(`Line ${name} of many`, { exact: false });
export const path = async (page: Page) => ({
  workspace_id: await workspaceId(page, "family"),
  page_id: pageIdOf(page),
});

/** Somebody else, or a program, writes another text in the place of one. */
export const exchange = async (page: Page, old: string, now: string) => {
  const written = await call(page, "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown", {
    path: await path(page),
    body: { mode: "exchange", pieces: [{ old, new: now, all: false }] },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
};

export const FIRST = "Line a5 of many, which says nothing else.";
export const MORE = "\n\nSomebody else has written this line.\n\nAnd this one.";

/** Far enough above to be out of sight, and near enough that a picture there is loaded. */
const NEAR = "Line b1 of many, which says nothing else.";
const LETTER = "x";

/** How many pictures that somebody else puts above have come: each is another file, so none is there already. */
const COME = `[...document.querySelectorAll('.ProseMirror > [data-block="image"] img')]
  .filter((one) => one.complete && one.naturalHeight === 640).length`;

/**
 * Somebody writes in the middle of the page, and has not scrolled since: then somebody else adds lines above, and a
 * picture, which comes later than its block.
 */
const thenOthersWrite = (
  what: string,
  name: string,
  keys: (page: Page) => Promise<void>,
): Deed => ({
  what: `${what}, and then somebody else writes above and a picture comes`,
  reflows: true,
  at: line(name),
  act: async (page) => {
    await line(name)(page).click();
    await expect(text(page)).toBeFocused();
    await keys(page);
    await exchange(page, FIRST, FIRST + MORE);
    await expect(text(page)).toContainText("Somebody else has written");
    await note(page);
    await exchange(page, FIRST + MORE, FIRST);
    await expect(text(page)).not.toContainText("Somebody else has written");
    await note(page);
    const photo = await upload(page, pageIdOf(page), "late.png", picture(300, 640), "image/png");
    const shown = `${NEAR}\n\n![Late](zettel:file/${photo})`;
    await exchange(page, NEAR, shown);
    await expect.poll(() => page.evaluate(COME)).toBe(1);
    await note(page);
    await exchange(page, shown, NEAR);
    await expect.poll(() => page.evaluate(COME)).toBe(0);
    await note(page);
  },
});
export const OTHERS: Deed[] = [
  thenOthersWrite("a letter is typed", "b20", (page) => page.keyboard.type(LETTER)),
  thenOthersWrite("an arrow key is pressed", "b21", (page) => page.keyboard.press("ArrowDown")),
  thenOthersWrite("a letter is typed and undone", "b22", async (page) => {
    await page.keyboard.type(LETTER);
    await page.keyboard.press("ControlOrMeta+z");
  }),
  thenOthersWrite("something is pasted", "b23", async (page) => {
    const before = (await text(page).innerText()).length;
    await page.keyboard.press("Shift+ArrowLeft");
    await page.keyboard.press("ControlOrMeta+c");
    await page.keyboard.press("ArrowRight");
    // By the keys: Firefox gives nothing to a paste that a script makes.
    await page.keyboard.press("ControlOrMeta+v");
    await expect.poll(async () => (await text(page).innerText()).length).toBeGreaterThan(before);
  }),
];
