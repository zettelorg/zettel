import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Property } from "@/api/types";
import { valueIn } from "@/api/values";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";

import { cellOf, openTasks, reload } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import {
  amount,
  aRow,
  aView,
  due,
  inOption,
  notes,
  points,
  status,
  tasks,
} from "@/test/databases/things";

/** What becomes of what somebody writes when the server is slow, and when others change the table meanwhile. */

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;
const SEARCH = `POST ${W}/databases/{page_id}/search` as const;
const unsaved = () => screen.findByRole("list", { name: "Values that are not saved" });

const few = (...columns: Property[]) => ({ columns });
const rows = (count = 3) =>
  Array.from({ length: count }, (_, n) => aRow(n + 1, { [points.id]: amount(n + 1) }));
const stored = (server: DatabaseServer, n: number, column: Property) =>
  valueIn(server.row(aRow(n).id).values, column.id);
const field = () => screen.getByRole("textbox", { name: "Points of Row 1" });

describe("a cell that was only opened", () => {
  it("changes nothing of a value that waits for its person", async () => {
    const refuses = { [VALUES]: () => apiFailure("forbidden", { message: "you may not" }) };
    const { user, api } = await openTasks(rows(), few(points, due), { more: refuses });
    await user.click(await cellOf("Row 1", 1));
    await user.clear(field());
    await user.keyboard("5{Enter}");
    await unsaved();
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("{Tab}");
    expect(await unsaved()).toHaveTextContent("“5” was not saved in Points of Row 1");
    // The calendar of a date as well.
    await user.click(await cellOf("Row 1", 2));
    await user.click(await screen.findByRole("button", { name: "Done" }));
    expect(api.calls(VALUES)).toHaveLength(1);
  });
});

describe("the line for a new row", () => {
  it("is empty again after each row, also for whoever comes down from another column", async () => {
    const { user, server } = await openTasks(rows(1), few(points));
    act(() => screen.getByRole("gridcell", { name: "1" }).focus());
    await user.keyboard("{ArrowDown}Dig the beds{Enter}Compost{Enter}");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Dig the beds", "Compost"]));
  });
});

describe("somebody who is writing in a cell", () => {
  const typing = async () => {
    const app = await openTasks(rows(), { ...few(points), views: [aView(1)] });
    await app.user.click(await cellOf("Row 1", 1));
    await app.user.clear(field());
    await app.user.keyboard("42");
    return app;
  };
  const views = (server: DatabaseServer, change: Partial<ReturnType<typeof aView>>) => {
    server.database = { ...server.database, views: [aView(1, change)] };
  };

  it.each<[string, (server: DatabaseServer) => void]>([
    ["hides its column", (server) => views(server, { hidden: [points.id] })],
    ["shows it as a calendar", (server) => views(server, { layout: "calendar" })],
    [
      "deletes the column",
      (server) => {
        server.database = { ...server.database, columns: [] };
      },
    ],
  ])("keeps and sees what they typed when somebody else %s", async (_, change) => {
    const { server, say } = await typing();
    change(server);
    act(() => say({ type: "properties_changed", database_ids: [tasks.id] }));
    expect(await unsaved()).toHaveTextContent("“42” was typed in Points of Row 1 and not saved");
  });

  it("does so when the row goes to the trash, and can write in the others", async () => {
    const { user, server, say } = await typing();
    server.rows.delete(aRow(1).id);
    act(() => say({ type: "pages_removed", page_ids: [aRow(1).id] }));
    expect(await unsaved()).toHaveTextContent("“42” was typed in Points of Row 1 and not saved");
    await user.click(await cellOf("Row 2", 1));
    await user.clear(await screen.findByRole("textbox", { name: "Points of Row 2" }));
    await user.keyboard("7{Enter}");
    await waitFor(() => expect(stored(server, 2, points)).toEqual(amount(7)));
  });
});

describe("a day that was chosen in the calendar", () => {
  it("is there after a reload, also when nobody has pressed Done", async () => {
    const { user, unmount } = await openTasks(rows(), few(due));
    await user.click(await cellOf("Row 1", 1));
    fireEvent.change(await screen.findByLabelText("Day"), { target: { value: "2026-12-24" } });
    unmount();
    await reload();
    const { user: later, server } = await openTasks(rows(), few(due));
    await later.click(within(await unsaved()).getByRole("button", { name: "Save it" }));
    await waitFor(() =>
      expect(stored(server, 1, due)).toMatchObject({ day: "2026-12-24", last_day: null }),
    );
  });
});

describe("an option that takes long to make", () => {
  it("is chosen in its cell, and does not close the one that somebody is in by then", async () => {
    const made = deferred();
    const later = { id: testId("OptionId", 9), name: "Later", color: "blue" } as const;
    const { user, server } = await openTasks(rows(), few(status, notes), {
      more: {
        [`POST ${W}/properties/{property_id}/options`]: async () => {
          await made.promise;
          const options = [...(status.options ?? []), later];
          server.database = { ...server.database, columns: [{ ...status, options }, notes] };
          return later;
        },
      },
    });
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("Later{Enter}");
    await user.keyboard("{Tab}");
    await user.click(await cellOf("Row 2", 2));
    await user.keyboard("Ask A");
    made.resolve();
    await waitFor(() => expect(stored(server, 1, status)).toEqual(inOption(later)));
    await user.keyboard("na");
    expect(screen.getByRole("textbox", { name: "Notes of Row 2" })).toHaveValue("Ask Ana");
  });
});

describe("rows that have to be read first", () => {
  /** Marks from the first row to the last one that is asked for, while the server takes its time. */
  async function marked(count: number) {
    const app = await openTasks(rows(250), few(points));
    await app.user.click(await cellOf("Row 1", 1));
    await app.user.keyboard("{Escape}");
    const wait = deferred();
    app.server.hold = wait.promise;
    const before = app.api.calls(SEARCH).length;
    const values = Array.from({ length: count }, (_, n) => String(1000 + n)).join("\n");
    fireEvent.paste(await cellOf("Row 1", 1), { clipboardData: { getData: () => values } });
    await waitFor(() => expect(app.api.calls(SEARCH).length).toBeGreaterThan(before));
    return { ...app, wait };
  }

  it("get what was pasted for them, also when somebody has put a row above meanwhile", async () => {
    const { server, say, wait } = await marked(200);
    server.rows.set(aRow(999).id, { row: aRow(999), at: -1 });
    act(() => say({ type: "pages_changed", page_ids: [aRow(999).id] }));
    wait.resolve();
    await waitFor(() => expect(stored(server, 1, points)).toEqual(amount(1000)));
    await waitFor(() => expect(stored(server, 100, points)).toEqual(amount(1099)));
    expect(stored(server, 999, points)).toBeNull();
  });

  it("get nothing when one of them is gone, and that is said", async () => {
    const { server, say, wait, api } = await marked(200);
    server.rows.delete(aRow(20).id);
    act(() => say({ type: "pages_removed", page_ids: [aRow(20).id] }));
    wait.resolve();
    expect((await screen.findAllByText("Nothing was pasted")).length).toBeGreaterThan(0);
    expect(api.calls(`PATCH ${W}/databases/{page_id}/rows`)).toHaveLength(0);
  });
});

describe("an undo right after", () => {
  const D = `${W}/databases/{page_id}`;
  it.each([
    ["a move", "{Alt>}{ArrowDown}{/Alt}", `PATCH ${D}/rows/{row_page_id}`],
    ["a trashing", null, `POST ${W}/trash`],
  ] as const)("%s takes that back, and not what was done before it", async (_, keys, route) => {
    const wait = deferred();
    const app = await openTasks(rows(), few(points), {
      more: {
        [route]: async (call: never) => {
          await wait.promise;
          return app.server.handlers[route]?.(call);
        },
      },
    });
    const { user, server, api } = app;
    await user.click(await cellOf("Row 1", 1));
    await user.clear(field());
    await user.keyboard("5{Enter}");
    await waitFor(() => expect(stored(server, 1, points)).toEqual(amount(5)));
    act(() => screen.getByRole("gridcell", { name: "Row 1" }).focus());
    if (keys !== null) await user.keyboard(keys);
    else {
      await user.click(screen.getByRole("button", { name: "Actions for Row 1" }));
      await user.click(await screen.findByRole("menuitem", { name: "Move to trash" }));
    }
    act(() => screen.getByRole("gridcell", { name: "Row 2" }).focus());
    await user.keyboard("{Control>}z{/Control}");
    wait.resolve();
    await waitFor(() => expect(api.calls(route)).not.toHaveLength(0));
    await screen.findByText(/^Undone: /);
    expect(stored(server, 1, points)).toEqual(amount(5));
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 2", "Row 3"]));
  });
});

describe("somebody who signs out", () => {
  it("is asked about a value that is not saved, and shown it", async () => {
    const refuses = { [VALUES]: () => apiFailure("forbidden", { message: "you may not" }) };
    const { user, api } = await openTasks(rows(), few(points), { more: refuses });
    await user.click(await cellOf("Row 1", 1));
    await user.clear(field());
    await user.keyboard("5{Enter}");
    await unsaved();
    await user.click(screen.getByRole("button", { name: /^Account: / }));
    await user.click(await screen.findByRole("menuitem", { name: "Sign out" }));
    const asked = await screen.findByRole("dialog", { name: "Not everything is saved yet" });
    expect(within(asked).getByRole("textbox", { name: "Text that is not saved" })).toHaveValue("5");
    expect(api.calls("POST /api/auth/logout")).toHaveLength(0);
  });
});
