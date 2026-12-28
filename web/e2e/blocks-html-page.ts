import { expect, type FrameLocator, type Page } from "@playwright/test";

import { openPage, paste } from "./blocks-page.ts";
import { call, workspaceId } from "./support/app.ts";
import { pageIdOf } from "./support/pages.ts";

/** What the browser tests of HTML blocks share. */

export const FRAME = 'iframe[title="What the HTML shows"]';

/** What the first HTML block shows. A frame that is to take the place of it stands behind it until then. */
export const result = (page: Page): FrameLocator => page.locator(FRAME).first().contentFrame();

export const sourceOf = (page: Page) => page.locator('[data-block="codeBlock"] code');

export const question = (page: Page) => page.getByText(/^This block has scripts/);

/** Says yes to the source that the first block with a question shows. */
export const sayYes = (page: Page): Promise<void> =>
  page.getByRole("button", { name: "Run its scripts" }).first().click();

/** Presses the button that lies over the first block, for what is in it. */
export const goInto = (page: Page): Promise<void> =>
  page
    .getByRole("button", { name: /^Use this block/ })
    .first()
    .click();

/** Makes an HTML block of the empty line with the caret, and pastes its source. */
export async function writeHtml(page: Page, source: string): Promise<void> {
  await page.keyboard.type("/html");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Write or paste HTML/)).toBeVisible();
  await paste(page, "", source);
}

/** The same with a yes to its scripts. */
export async function runHtml(page: Page, source: string): Promise<void> {
  await writeHtml(page, source);
  await sayYes(page);
}

/** A new page with one HTML block. */
export async function openHtml(page: Page, source: string, room?: string): Promise<void> {
  await openPage(page, room);
  await writeHtml(page, source);
}

export async function openRunning(page: Page, source: string): Promise<void> {
  await openPage(page);
  await runHtml(page, source);
}

/** A line of text, or an HTML block with that source. */
export type Written = { line: string } | { html: string; height?: number };

/** Puts blocks on the page that is open, as a program does. Each has the same id every time. */
export async function putBlocks(page: Page, written: readonly Written[]): Promise<void> {
  const path = { workspace_id: await workspaceId(page, "family"), page_id: pageIdOf(page) };
  const blocks = written.map((one, index) => ({
    id: `block${index}`,
    indent: 0,
    content:
      "line" in one
        ? {
            type: "paragraph" as const,
            text: [{ type: "text" as const, text: one.line, marks: [] }],
          }
        : { type: "html" as const, height: one.height ?? null, text: one.html },
  }));
  const { status } = await call(page, "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body", {
    path,
    body: { mode: "replace", expected: null, blocks },
  });
  expect(status).toBe(200);
  await expect(page.locator(".ProseMirror > .blk")).toHaveCount(written.length);
}

export const line = (page: Page, index: number) => page.locator(".blk-text").nth(index);

/** A page with these blocks, whose first source somebody has let run. */
export async function openRun(page: Page, written: readonly Written[]): Promise<void> {
  await openPage(page);
  await putBlocks(page, written);
  await sayYes(page);
  await expect(question(page)).toHaveCount(0);
}

/** Types in a line of the page as a person does, a moment for each letter. */
export async function typeIn(page: Page, index: number, text: string): Promise<void> {
  await line(page, index).click();
  await page.keyboard.press("End");
  await page.keyboard.type(text, { delay: 25 });
}

/** Writes down every key it gets, and what else happens to it. */
export const LISTENS = `<input id="i"><input id="j"><p id="got"></p><script>
  const got = document.getElementById("got"), i = document.getElementById("i"), j = document.getElementById("j");
  addEventListener("keydown", (event) => { got.append(event.key + " "); }, true);
</script>`;
