import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Row, View } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { cellOf, names, openTasks } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import {
  amount,
  aRow,
  aView,
  doing,
  done,
  notes,
  points,
  status,
  tasks,
  todo,
} from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const D = `${W}/databases/{page_id}` as const;
const VIEW = `PATCH ${D}/views/{view_id}` as const;
const VIEWS = `POST ${D}/views` as const;
const ROWS = `POST ${D}/rows` as const;
const OPTION = `PATCH ${W}/properties/{property_id}/options/{option_id}` as const;

const rows = (): Row[] => [1, 2].map((n) => aRow(n, { [points.id]: amount(n) }));
const columns = [status, points, notes];

/** A server that answers to changes of a view, one after the other, only when the test says so. */
async function slowly(view: Partial<View> = {}) {
  const waiting: ReturnType<typeof deferred>[] = [];
  let server: DatabaseServer | null = null;
  const app = await openTasks(
    rows(),
    { columns, views: [aView(1, view)] },
    {
      more: {
        [VIEW]: async (call) => {
          const turn = deferred();
          waiting.push(turn);
          await turn.promise;
          const answer = await server?.handlers[VIEW]?.(call);
          if (answer === undefined) throw new Error("no answer");
          return answer;
        },
      },
    },
  );
  server = app.server;
  const answer = async () => {
    await waitFor(() => expect(waiting).not.toHaveLength(0));
    waiting.shift()?.resolve();
  };
  return { ...app, answer };
}

const press = (name: string) =>
  fireEvent.click(screen.getByRole("menuitemcheckbox", { name }), { detail: 1 });
const headers = () =>
  screen.getAllByRole("columnheader").map(({ textContent }) => textContent || "+");

async function openColumns(user: Awaited<ReturnType<typeof openTasks>>["user"]) {
  await user.click(await screen.findByRole("button", { name: "View" }));
  const all = await screen.findByRole("menuitem", { name: "Columns" });
  act(() => all.focus());
  await user.keyboard("{ArrowRight}");
  await screen.findByRole("menuitemcheckbox", { name: "Status" });
}

describe("two settings of a view that are pressed quickly", () => {
  it("hide both columns, and the ticks say so at once", async () => {
    const { user, api, server, say, answer } = await slowly();
    await openColumns(user);
    press("Status");
    press("Points");
    expect(screen.getByRole("menuitemcheckbox", { name: "Status" })).not.toBeChecked();
    expect(screen.getByRole("menuitemcheckbox", { name: "Points" })).not.toBeChecked();
    await answer();
    await waitFor(() => expect(api.calls(VIEW)).toHaveLength(2));
    // What is read between the two has only the first one.
    act(() => say({ type: "properties_changed", database_ids: [tasks.id] }));
    await waitFor(() => expect(headers()).toEqual(["Name", "Points", "Notes", "+"]));
    expect(screen.getByRole("menuitemcheckbox", { name: "Points" })).not.toBeChecked();
    press("Notes");
    await answer();
    await answer();
    await waitFor(() => expect(headers()).toEqual(["Name", "+"]));
    expect(api.calls(VIEW).map(({ body }) => body)).toEqual([
      { hidden: [status.id] },
      { hidden: [status.id, points.id] },
      { hidden: [status.id, points.id, notes.id] },
    ]);
    expect(server.database.views[0]?.hidden).toEqual([status.id, points.id, notes.id]);
  });

  it("make a column wider twice, and move two of them, whatever is read meanwhile", async () => {
    const { user, server, say, answer } = await slowly();
    await user.click(await screen.findByRole("button", { name: "Points" }));
    const width = await screen.findByRole("menuitem", { name: "Width" });
    act(() => width.focus());
    await user.keyboard("{ArrowRight}");
    const wider = await screen.findByRole("menuitem", { name: "Wider" });
    fireEvent.click(wider);
    act(() => say({ type: "properties_changed", database_ids: [tasks.id] }));
    fireEvent.click(wider);
    // An open menu takes the names of everything else away.
    const head = () => screen.getByText("Points").closest('[role="columnheader"]');
    expect(head()).toHaveStyle({ width: "190px" });
    await user.keyboard("{Escape}{Escape}{Escape}");
    for (const name of ["Points", "Notes"]) {
      await user.click(await screen.findByRole("button", { name }));
      await user.click(await screen.findByRole("menuitem", { name: "Move left" }));
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    }
    const wanted = ["Name", "Points", "Notes", "Status", "+"];
    expect(headers()).toEqual(wanted);
    for (let n = 0; n < 4; n += 1) {
      await answer();
      act(() => say({ type: "properties_changed", database_ids: [tasks.id] }));
      expect(headers()).toEqual(wanted);
      expect(head()).toHaveStyle({ width: "190px" });
    }
    await waitFor(() =>
      expect(server.database.views[0]).toMatchObject({
        column_order: [points.id, notes.id, status.id],
        widths: [{ property: points.id, width: 190 }],
      }),
    );
    await waitFor(() => expect(headers()).toEqual(wanted));
  });

  it("fold two groups", async () => {
    const { server, answer } = await slowly({ group_by: status.id });
    const fold = async (name: RegExp) => {
      const group = await screen.findByRole("gridcell", { name });
      fireEvent.click(within(group).getByRole("button", { name: "Fold the group" }));
    };
    await fold(/^No Status/);
    await fold(/^To do/);
    await answer();
    await answer();
    await waitFor(() => expect(server.database.views[0]?.folded).toHaveLength(2));
  });

  it("take back only the one that the server refuses", async () => {
    let refused = 0;
    const app = await openTasks(
      rows(),
      { columns },
      {
        more: {
          [VIEW]: (call) => {
            refused += 1;
            if (refused === 1) return apiFailure("forbidden", { message: "not now" });
            const answer = app.server.handlers[VIEW]?.(call);
            if (answer === undefined) throw new Error("no answer");
            return answer;
          },
        },
      },
    );
    await openColumns(app.user);
    press("Status");
    press("Points");
    await waitFor(() => expect(app.server.database.views[0]?.hidden).toEqual([points.id]));
    await waitFor(() => expect(headers()).toEqual(["Name", "Status", "Notes", "+"]));
    expect(screen.getByRole("menuitemcheckbox", { name: "Status" })).toBeChecked();
  });

  it("save for everybody what is set, and not what is set while that is on its way", async () => {
    const { user, api, server, answer } = await slowly();
    const sort = async (column: string, how: string) => {
      await user.click(await screen.findByRole("button", { name: column }));
      await user.click(await screen.findByRole("menuitem", { name: how }));
    };
    await sort("Points", "Move left");
    await sort("Points", "Largest first");
    // One's own change that is still on its way is nobody else's.
    await user.click(await screen.findByRole("button", { name: "Save for everybody" }));
    await answer();
    await waitFor(() => expect(api.calls(VIEW)).toHaveLength(2));
    await sort("Notes", "Sort A to Z");
    await answer();
    await waitFor(() => expect(server.database.views[0]?.sorts).toHaveLength(1));
    expect(server.database.views[0]?.sorts[0]).toMatchObject({ property: points.id });
    expect(screen.getByText("Only you see the rows like this.")).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByRole("columnheader", { name: "Notes" })).toHaveAttribute("aria-sort"),
    );
    expect(screen.queryByText("Somebody has changed this view meanwhile")).toBeNull();
  });
});

it("moves an option by two places with two quick presses", async () => {
  const { user, api, server } = await openTasks(
    rows(),
    { columns },
    {
      more: {
        [OPTION]: ({ body }) => {
          const all = [todo, doing];
          const at = all.findIndex(({ id }) => id === body.after_option_id) + 1;
          const options = all.toSpliced(at, 0, done);
          server.database = {
            ...server.database,
            columns: [{ ...status, options }, points, notes],
          };
          return done;
        },
      },
    },
  );
  await user.click(await screen.findByRole("button", { name: "Status" }));
  await user.click(await screen.findByRole("menuitem", { name: "Edit options…" }));
  const up = await screen.findByRole("button", { name: "Move Done up" });
  fireEvent.click(up);
  fireEvent.click(up);
  await waitFor(() => expect(api.calls(OPTION)).toHaveLength(2));
  expect(api.calls(OPTION).map(({ body }) => body)).toEqual([
    { after_option_id: todo.id },
    { position: "first" },
  ]);
});

describe("a view that the server does not make", () => {
  it("leaves the name that was typed for it in its dialog", async () => {
    const { user } = await openTasks(
      rows(),
      { columns },
      { more: { [VIEWS]: () => apiFailure("bad_request", { message: "not this name" }) } },
    );
    await user.click(await screen.findByRole("button", { name: "Points" }));
    await user.click(await screen.findByRole("menuitem", { name: "Largest first" }));
    await user.click(await screen.findByRole("button", { name: "Save as a new view…" }));
    const field = await screen.findByRole("textbox", { name: "Name of the view" });
    await user.clear(field);
    await user.type(field, "By points{Enter}");
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("alert")).toBeInTheDocument());
    expect(field).toHaveValue("By points");
    expect(screen.getByText("Only you see the rows like this.")).toBeInTheDocument();
  });
});

describe("the line for a new row", () => {
  it.each([
    ["Escape", "{Enter}x{Escape}"],
    ["nothing typed", "{Enter}{Tab}"],
    ["the field left empty", "{Enter}{Enter}"],
  ])("makes the row before no second time: %s", async (_, keys) => {
    const { user, api, server } = await openTasks([], { columns: [status] });
    await user.click(await screen.findByText("Type a name to make the first row"));
    await user.keyboard("Order seeds{Enter}");
    await waitFor(() => expect(server.titles()).toEqual(["Order seeds"]));
    await user.keyboard(keys);
    await user.keyboard("{Escape}");
    await user.click(await cellOf("Order seeds", 1));
    expect(await names()).toEqual(["Order seeds"]);
    expect(api.calls(ROWS)).toHaveLength(1);
  });
});

it("makes one row for a double press on “New row”", async () => {
  const { api, server } = await openTasks(rows(), { columns });
  const button = await screen.findByRole("button", { name: "New row" });
  fireEvent.click(button);
  fireEvent.click(button);
  await waitFor(() => expect(server.titles()).toHaveLength(3));
  expect(api.calls(ROWS)).toHaveLength(1);
});

it("deletes an option once with a double press, and says nothing of the second one", async () => {
  const { user, api } = await openTasks(rows(), { columns, level: "full" });
  await user.click(await screen.findByRole("button", { name: "Status" }));
  await user.click(await screen.findByRole("menuitem", { name: "Edit options…" }));
  const gone = await screen.findByRole("button", { name: "Delete Doing" });
  fireEvent.click(gone);
  fireEvent.click(gone);
  const back = await screen.findByRole("button", { name: "Bring back Doing" });
  fireEvent.click(back);
  fireEvent.click(back);
  await screen.findByRole("button", { name: "Delete Doing" });
  expect(api.calls(`DELETE ${W}/properties/{property_id}/options/{option_id}`)).toHaveLength(1);
  expect(api.calls(`POST ${W}/properties/{property_id}/options/{option_id}/restore`)).toHaveLength(
    1,
  );
  expect(screen.queryByRole("alert")).toBeNull();
});

it("leaves the keyboard where somebody has pressed when they leave the name of a new card", async () => {
  const views = [aView(1, { layout: "board", group_by: status.id })];
  const { user } = await openTasks(rows(), { columns, views });
  const [add] = await screen.findAllByRole("button", { name: "New card" });
  if (add === undefined) throw new Error("no column");
  await user.click(add);
  await user.keyboard("Weed");
  const title = screen.getByRole("textbox", { name: "Title" });
  await user.click(title);
  expect(title).toHaveFocus();
  await user.click(add);
  await user.keyboard("{Escape}");
  expect(add).toHaveFocus();
});
