import { expect, type Page } from "@playwright/test";

import { call, itemsIn, workspaceId } from "./app.ts";
import { pageAddress } from "./pages.ts";
import { searchFor } from "./search.ts";

/** Pages that somebody writes in the browser, and the search that finds them a moment later. */

const W = "/api/workspaces/{workspace_id}";

/** Types a text into a page, as somebody does. */
export async function write(page: Page, id: string, text: string): Promise<void> {
  await page.goto(pageAddress(id));
  const body = page.getByRole("textbox", { name: "Page text" });
  await body.click();
  await page.keyboard.type(text);
}

/**
 * Waits until a search finds something. The server reads a page a moment after it was changed, and
 * an open list keeps what it was told for a while.
 */
export async function searchable(page: Page, text: string, tag_ids: string[] = []) {
  const workspace_id = await workspaceId(page, "family");
  const found = async () => {
    const { status, body } = await call(page, `POST ${W}/search`, {
      path: { workspace_id },
      body: searchFor(text, tag_ids),
    });
    // A refusal is no search that has not found it yet.
    expect(status, JSON.stringify(body)).toBe(200);
    return itemsIn(body).length > 0;
  };
  await expect.poll(found, { timeout: 15_000 }).toBe(true);
}
