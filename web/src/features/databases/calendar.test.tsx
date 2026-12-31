import { act, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { readDay } from "@/api/days";
import type { PropertyValue } from "@/api/types";
import { valueIn } from "@/api/values";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { setMediaQuery } from "@/test/dom";
import { drag } from "@/test/drag";

import { openTasks } from "./testing/open";
import { aRow, aView, due } from "./testing/things";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const VALUES = "PATCH /api/workspaces/{workspace_id}/pages/{page_id}/properties";

function on(first: string, last: string | null = null): PropertyValue {
  const [day, last_day] = [readDay(first), last === null ? null : readDay(last)];
  if (day === null) throw new Error("no day");
  return { kind: "date", day, last_day };
}

const view = aView(1, { name: "Calendar", layout: "calendar", date_property: due.id });
const rows = () => [
  aRow(1, { [due.id]: on("2026-12-09") }),
  aRow(2, { [due.id]: on("2026-12-15", "2026-12-17") }),
  aRow(3),
];

const open = (changes = {}) => openTasks(rows(), { columns: [due], views: [view], ...changes });
const cell = async (day: string) => {
  const grid = await screen.findByRole("grid", { name: "Tasks" });
  const found = grid.querySelector<HTMLElement>(`[data-day="${day}"]`);
  if (found === null) throw new Error(`${day} is not shown`);
  return found;
};
const bar = (name: string) => screen.findByRole("button", { name: new RegExp(`^${name},`) });

describe("a calendar", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 10, 12) });
    return () => vi.useRealTimers();
  });

  it("shows each row on its days, and none without a date", async () => {
    const { api } = await open();
    expect(await screen.findByRole("heading", { name: "December 2026" })).toBeInTheDocument();
    expect(
      within(await cell("2026-12-09")).getByRole("button", { name: /^Row 1/ }),
    ).toBeInTheDocument();
    expect(await bar("Row 2")).toHaveAccessibleName(/^Row 2, Dec 15\s–\s17$/);
    expect(screen.queryByRole("button", { name: /^Row 3/ })).toBeNull();
    const [asked] = api.calls("POST /api/workspaces/{workspace_id}/databases/{page_id}/search");
    expect(asked?.body).toMatchObject({ from: "2026-11-29", to: "2027-01-02" });
  });

  it("takes a row to another day, and it stays as long as it was", async () => {
    const { api, server } = await open();
    const held = drag(await bar("Row 2"));
    held?.over(await cell("2026-12-22"), { part: 1 });
    held?.drop();
    expect(await bar("Row 2")).toHaveAccessibleName(/^Row 2, Dec 22\s–\s24$/);
    await waitFor(() => expect(api.calls(VALUES)).toHaveLength(1));
    expect(api.calls(VALUES)[0]).toMatchObject({
      body: {
        values: { [due.id]: "2026-12-22/2026-12-24" },
        expected: { [due.id]: "2026-12-15/2026-12-17" },
      },
    });
    await waitFor(() =>
      expect(valueIn(server.row(aRow(2).id).values, due.id)).toEqual(
        on("2026-12-22", "2026-12-24"),
      ),
    );
  });

  it("goes from day to day with the arrows, and into a day with Enter", async () => {
    const { user } = await open();
    act(() => screen.getByRole("gridcell", { current: "date" }).focus());
    await user.keyboard("{ArrowLeft}");
    await waitFor(async () => expect(document.activeElement).toBe(await cell("2026-12-09")));
    await user.keyboard("{Enter}");
    expect(document.activeElement).toHaveAccessibleName(/^Row 1/);
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(await cell("2026-12-09"));
  });

  it("carries a row with the keys, and says on which day it is", async () => {
    const { user, api } = await open();
    const held = await bar("Row 1");
    act(() => held.focus());
    await user.keyboard(" {ArrowRight}{ArrowDown}");
    expect(await bar("Row 1")).toHaveAccessibleName(/^Row 1, Dec 17$/);
    expect(document.activeElement).toBe(await bar("Row 1"));
    expect(api.calls(VALUES)).toHaveLength(0);
    await user.keyboard("{Enter}");
    await waitFor(() => expect(api.calls(VALUES)).toHaveLength(1));
    expect(await screen.findByText("Row 1 is on Dec 17 now.")).toBeInTheDocument();
  });

  it("shows other months, and a week", async () => {
    const { user, api } = await open();
    await user.click(await screen.findByRole("button", { name: "The next month" }));
    expect(await screen.findByRole("heading", { name: "January 2027" })).toBeInTheDocument();
    const SEARCH = "POST /api/workspaces/{workspace_id}/databases/{page_id}/search";
    await waitFor(() =>
      expect(api.calls(SEARCH).at(-1)?.body).toMatchObject({ from: "2026-12-27" }),
    );
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Row 1/ })).toBeNull());
  });

  it("says how many rows have no date, and lists them", async () => {
    const { user } = await open();
    const more = await screen.findByRole("button", { name: "1 row has no date" });
    expect(more).toHaveAttribute("aria-expanded", "false");
    await user.click(more);
    const list = screen.getByRole("region", { name: "Rows without a date" });
    expect(within(list).getByRole("button", { name: "Row 3" })).toBeInTheDocument();
  });

  it("marks today on a phone, and lets a day be chosen on which nothing is", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const { user } = await open();
    const today = await screen.findByRole("button", { name: "Thursday, December 10" });
    expect(today).toHaveAttribute("aria-current", "date");
    expect(screen.getByRole("button", { name: "Wednesday, December 9, 1 row" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Saturday, December 12" }));
    expect(screen.getByText("Nothing is on this day.")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "New row on Saturday, December 12" }),
    ).toBeInTheDocument();
  });

  it("lets somebody who only reads look and open, and nothing else", async () => {
    await open({ level: "view" });
    expect(drag(await bar("Row 1"))).toBeNull();
    expect(screen.queryByRole("button", { name: /^New row/ })).toBeNull();
  });
});
