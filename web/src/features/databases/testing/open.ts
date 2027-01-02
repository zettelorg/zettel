import { screen, waitFor, within } from "@testing-library/react";
import { expect } from "vitest";

import type { Database, Row } from "@/api/types";
import { addressOf, openApp, type Opening } from "@/test/workspace";

import { runErasers } from "@/lib/erasers";
import { DatabaseServer } from "@/test/databases/server";
import { tasks } from "@/test/databases/things";

/** Opens the database "Tasks" in the app, on a server that has these rows, and waits for them. */
export async function openTasks(
  rows: readonly Row[],
  changes: Partial<Database> = {},
  options: Partial<Opening> = {},
) {
  const server = new DatabaseServer(rows, changes);
  const app = await openApp({
    pages: server.pages,
    at: addressOf(tasks),
    ...options,
    more: { ...server.handlers, ...options.more },
  });
  await waitFor(() =>
    expect(
      app.api.calls("POST /api/workspaces/{workspace_id}/databases/{page_id}/search"),
    ).not.toHaveLength(0),
  );
  return { ...app, server };
}

/** The table itself, once its rows are there. */
export const theTable = () => screen.findByRole("grid", { name: "Tasks" });

/** The texts of the rows that are drawn, each as its cells. */
export async function cells(): Promise<string[][]> {
  const table = await theTable();
  return within(table)
    .getAllByRole("row")
    .slice(1)
    .map((row) =>
      within(row)
        .getAllByRole("gridcell")
        .map((cell) => cell.textContent),
    );
}

/** The names of the rows that are drawn, without the line for a new one. */
export const names = async () =>
  (await cells()).filter((row) => row.length > 1).map(([name = ""]) => name);

/** The cell of a row in a column, by the text of its name and the number of the column. */
export async function cellOf(name: string, column: number): Promise<HTMLElement> {
  const table = await theTable();
  const row = await within(table).findByRole("row", { name: new RegExp(`^${name}`) });
  const cell = within(row).getAllByRole("gridcell")[column];
  if (cell === undefined) throw new Error(`${name} has no column ${column}`);
  return cell;
}

/** The tab is loaded anew: what was in memory is gone, and what the browser keeps is still there. */
export const reload = () => runErasers();
