import { expect, type FrameLocator, type Page } from "@playwright/test";

import { paste } from "./blocks-clipboard.ts";
import { openPage } from "./blocks-page.ts";
import { call, workspaceId } from "./support/app.ts";
import { pageIdOf } from "./support/pages.ts";
import type { Sink } from "./support/sink.ts";
import { slowProxy } from "./support/slow-proxy.ts";

/** What the browser tests of HTML blocks share. */

export const FRAME = 'iframe[title="What the HTML shows"]';

/** What the first HTML block shows. A frame that is to take the place of it stands behind it until then. */
export const result = (page: Page): FrameLocator => page.locator(FRAME).first().contentFrame();

export const sourceOf = (page: Page) => page.locator('[data-block="codeBlock"] code');

/** What a block says under a source with scripts. */
export const STILL = "This block has scripts. They do not run.";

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

/** A new page with one HTML block. */
export async function openHtml(page: Page, source: string, room?: string): Promise<void> {
  await openPage(page, room);
  await writeHtml(page, source);
}

/**
 * A line of text, an HTML block with that source, or a link that is shown as a preview or an embed. Such a
 * link says its address unless it has `words`.
 */
export type Written =
  | { line: string }
  | { html: string; height?: number }
  | { shows: "link_preview" | "embed"; href: string; words?: string };

function contentOf(one: Written) {
  if ("line" in one) {
    // A line without letters has no piece of text.
    const text = one.line === "" ? [] : [{ type: "text" as const, text: one.line, marks: [] }];
    return { type: "paragraph" as const, text };
  }
  if ("html" in one) return { type: "html" as const, height: one.height ?? null, text: one.html };
  const link = { type: "link" as const, href: one.href };
  const text = [{ type: "text" as const, text: one.words ?? one.href, marks: [link] }];
  return { type: one.shows, text };
}

/** Puts blocks on the page that is open, as a program does. Each has the same id every time. */
export async function putBlocks(page: Page, written: readonly Written[]): Promise<void> {
  const path = { workspace_id: await workspaceId(page, "family"), page_id: pageIdOf(page) };
  const blocks = written.map((one, index) => ({
    id: `block${index}`,
    indent: 0,
    content: contentOf(one),
  }));
  const { status } = await call(page, "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body", {
    path,
    body: { mode: "replace", blocks },
  });
  expect(status).toBe(200);
  await expect(page.locator(".ProseMirror > .blk")).toHaveCount(written.length);
}

export const line = (page: Page, index: number) => page.locator(".blk-text").nth(index);

/**
 * The page that is open, once more at a server whose empty page has lost the headers that lock it:
 * now the other server hears `heard` of the block. So it is those headers that kept it silent in
 * this engine, and a test that says "it heard nothing" fails when they are gone.
 */
export async function heardWithoutLocks(page: Page, sink: Sink, heard: string): Promise<void> {
  const weak = await slowProxy();
  weak.unlock("/sandbox/still");
  const other = await page.context().newPage();
  try {
    await other.goto(`${weak.origin}${new URL(page.url()).pathname}`);
    await expect.poll(() => sink.heard).toContain(heard);
  } finally {
    await other.close();
    await weak.close();
  }
}

/** A new page with these blocks. */
export async function openWith(page: Page, written: readonly Written[]): Promise<void> {
  await openPage(page);
  await putBlocks(page, written);
}

/** Types in a line of the page as a person does, a moment for each letter. */
export async function typeIn(page: Page, index: number, text: string): Promise<void> {
  await line(page, index).click();
  await page.keyboard.press("End");
  await page.keyboard.type(text, { delay: 25 });
}
