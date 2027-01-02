import { act, screen, waitFor } from "@testing-library/react";
import { expect, it, onTestFinished, vi } from "vitest";

import { readDay } from "@/api/days";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { openTasks } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import { aRow, aView, done, due, inOption, status, todo } from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const MOVE = `PATCH ${W}/databases/{page_id}/rows/{row_page_id}` as const;
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;

/** Whether the browser would ask before the tab goes. */
function isAsked(): boolean {
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return leaving.defaultPrevented;
}

const day = readDay("2026-12-09");
if (day === null) throw new Error("no day");
const rows = [
  aRow(1, { [status.id]: inOption(todo), [due.id]: { kind: "date", day, last_day: null } }),
  aRow(2, { [status.id]: inOption(done) }),
];

const ways = [
  ["a card", aView(1, { layout: "board", group_by: status.id }), "button", " {ArrowRight} "],
  ["a row of a table", aView(1), "gridcell", "{Alt>}{ArrowDown}{/Alt}"],
  [
    "a row of a calendar",
    aView(1, { layout: "calendar", date_property: due.id }),
    "button",
    " {ArrowRight} ",
  ],
] as const;

it.each(ways.flatMap((way) => [[...way, "stored"] as const, [...way, "refused"] as const]))(
  "the tab is held while %s is on its way to another place",
  async (...[, view, role, keys, how]) => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 10, 12) });
    onTestFinished(() => void vi.useRealTimers());
    const turn = deferred();
    let server: DatabaseServer | null = null;
    const slow = (route: typeof MOVE | typeof VALUES): MockHandlers => ({
      [route]: async (call: never) => {
        await turn.promise;
        if (how === "refused") return apiFailure("forbidden", { message: "no" });
        return server?.handlers[route]?.(call);
      },
    });
    const more = { ...slow(MOVE), ...slow(VALUES) };
    const app = await openTasks(rows, { columns: [status, due], views: [view] }, { more });
    ({ server } = app);
    const row = await screen.findByRole(role, { name: /^Row 1/ });
    act(() => row.focus());
    expect(isAsked()).toBe(false);
    await app.user.keyboard(keys);
    const sent = () => app.api.calls(MOVE).length + app.api.calls(VALUES).length;
    await waitFor(() => expect(sent()).toBe(1));
    expect(isAsked()).toBe(true);
    turn.resolve();
    if (how === "stored") await waitFor(() => expect(isAsked()).toBe(false));
    else {
      // What was refused is said. A value is kept until somebody decides about it, and a place is not.
      await screen.findAllByText(/was not (?:moved|saved)/);
      await waitFor(() => expect(isAsked()).toBe(view.layout === "calendar"));
    }
  },
);
