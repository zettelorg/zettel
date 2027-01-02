import { act, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { MockHandlers } from "@/test/api-mock";
import { DatabaseServer } from "@/test/databases/server";
import { aRow, points } from "@/test/databases/things";
import { setClientHeight } from "@/test/dom";
import { drag } from "@/test/drag";

import { openTasks, theTable } from "./testing/open";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const W = "/api/workspaces/{workspace_id}";
const SEARCH = `POST ${W}/databases/{page_id}/search` as const;
const rowsOf = (count: number) => Array.from({ length: count }, (_, at) => aRow(at + 1));
const cellOf = (name: string) => screen.getByRole("gridcell", { name });

/** Marks the second row with so many screens of 14 rows below it, and drags it over the first one. */
async function dragMany(rows: number, screens: number, more: MockHandlers = {}) {
  const app = await openTasks(rowsOf(rows), { columns: [points] }, { more });
  const around = (await theTable()).parentElement;
  if (around !== null) act(() => setClientHeight(around, 800));
  const second = cellOf("Row 2");
  act(() => second.focus());
  await app.user.keyboard(`{Shift>}${"{PageDown}".repeat(screens)}{/Shift}`);
  await app.user.pointer({ target: second, keys: "[MouseLeft>]" });
  const held = drag(second);
  const line = cellOf("Row 1").closest<HTMLElement>('[role="row"]');
  if (held === null || line === null) throw new Error("nothing to drag, or nowhere to");
  held.over(line, { part: 0 });
  held.drop();
  const moves = [
    `POST ${W}/pages/move`,
    `PATCH ${W}/databases/{page_id}/rows/{row_page_id}`,
  ] as const;
  return { sent: () => moves.flatMap((move) => app.api.calls(move)) };
}

it("more marked rows than can go at once stay where they are, and that is said", async () => {
  const { sent } = await dragMany(120, 8);
  await screen.findByText("At most 100 rows can be moved at once");
  expect(screen.getByText(/^113 are marked, and none of them was moved/)).toBeInTheDocument();
  expect(sent()).toHaveLength(0);
});

it("as many as can go at once go together", async () => {
  const { sent } = await dragMany(120, 6);
  await vi.waitFor(() => expect(sent()).toHaveLength(1));
  expect(sent()[0]?.body).toMatchObject({
    page_ids: rowsOf(86)
      .slice(1)
      .map(({ id }) => id),
  });
});

it("rows of which some are not loaded yet stay as well, and that is said", async () => {
  const server = new DatabaseServer(rowsOf(20), { columns: [points] });
  const { sent } = await dragMany(20, 1, {
    // Of the rest no answer comes.
    [SEARCH]: ({ body }) =>
      body.after === undefined
        ? server.search({ ...body, limit: 5 })
        : new Promise(() => undefined),
  });
  await screen.findByText("Not all of these rows are loaded yet");
  expect(sent()).toHaveLength(0);
});
