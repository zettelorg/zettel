import { expect, type Page } from "@playwright/test";

import type { NewDatabase, NewRow, NewView } from "../../src/api/types.ts";
import { call, type Plain, read, workspaceId } from "./app.ts";

const D = "/api/workspaces/{workspace_id}/databases";

/** What a row of a test has: its name, and its values by the names of the columns. */
export type RowOfTest = Pick<Plain<NewRow>, "title" | "values">;

/** Makes a database with its rows and views, in the name of the person of `page`, and answers with its id. */
export async function makeDatabase(
  page: Page,
  database: Plain<NewDatabase>,
  rows: readonly RowOfTest[],
  views: readonly Plain<NewView>[] = [],
): Promise<string> {
  const workspace_id = await workspaceId(page, "family");
  const made = await call(page, `POST ${D}`, { path: { workspace_id }, body: database });
  expect(made.status, JSON.stringify(made.body)).toBe(201);
  const path = { workspace_id, page_id: read(made.body, "id") };
  for (const body of rows) {
    const row = await call(page, `POST ${D}/{page_id}/rows`, { path, body });
    expect(row.status, JSON.stringify(row.body)).toBe(201);
  }
  for (const body of views) {
    const view = await call(page, `POST ${D}/{page_id}/views`, { path, body });
    expect(view.status, JSON.stringify(view.body)).toBe(201);
  }
  return path.page_id;
}

/** The day so many days from today, as a request says it. The browser and this process share a clock. */
export function dayFromNow(count: number): string {
  const now = new Date();
  const at = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate() + count));
  return at.toISOString().slice(0, 10);
}

export const table = (page: Page) => page.getByRole("main").getByRole("grid");
/** The row with this name, which is the first thing in it. */
export const rowOf = (page: Page, name: string) =>
  table(page)
    .getByRole("row")
    .filter({ has: page.getByRole("gridcell", { name, exact: false }) });
/** The cell of a row in the column with this number. The name is 0. */
export const cellOf = (page: Page, name: string, column: number) =>
  rowOf(page, name).getByRole("gridcell").nth(column);

/** The names of the rows, from top to bottom as they are drawn. */
export async function rowNames(page: Page): Promise<string[]> {
  const names = await table(page)
    .locator('[role="row"] [role="gridcell"][aria-colindex="1"]:not([aria-colspan])')
    .allInnerTexts();
  return names.map((name) => name.trim());
}

/**
 * Waits until the server has every value that was written here. A row and a value are drawn at once, before that: whoever reloads
 * in between is asked first, and finds them offered again instead of in the table.
 */
export async function valuesStored(page: Page): Promise<void> {
  const kept = 'Object.keys(localStorage).filter((name) => name.includes("form-draft:value:"))';
  await expect.poll(() => page.evaluate(kept)).toEqual([]);
}

/** The view with this name comes to the front, with its rows. */
export async function showView(page: Page, name: string): Promise<void> {
  await page.getByRole("tab", { name, exact: true }).click();
  await expect(page.getByRole("tab", { name, exact: true })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(page.getByRole("status", { name: "Loading the rows" })).toHaveCount(0);
}

/** Drags what `from` finds to the middle of what `to` finds, with the moves of a real mouse in between. */
export async function dragTo(page: Page, from: string, to: string): Promise<void> {
  const [start, end] = [page.locator(from).first(), page.locator(to).first()];
  await start.scrollIntoViewIfNeeded();
  const [one, other] = [await start.boundingBox(), await end.boundingBox()];
  if (one === null || other === null) throw new Error(`${from} or ${to} is not drawn`);
  await page.mouse.move(one.x + 15, one.y + one.height / 2);
  await page.mouse.down();
  await page.mouse.move(one.x + 30, one.y + one.height / 2 + 6, { steps: 4 });
  await page.mouse.move(other.x + other.width / 2, other.y + other.height / 2, { steps: 12 });
  await page.mouse.up();
}
