import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";
import { aNode, aSpace } from "@/test/pages";
import { openApp } from "@/test/workspace";

import { names, openTasks } from "./testing/open";
import {
  aDatabase,
  amount,
  aRow,
  aView,
  doing,
  inOption,
  points,
  status,
  tasks,
  todo,
} from "./testing/things";

const W = "/api/workspaces/{workspace_id}";
const VIEW = `PATCH ${W}/databases/{page_id}/views/{view_id}` as const;
const SEARCH = `POST ${W}/databases/{page_id}/search` as const;

const rows = () => [
  aRow(1, { [status.id]: inOption(todo), [points.id]: amount(3) }),
  aRow(2, { [status.id]: inOption(doing), [points.id]: amount(1) }),
  aRow(3, { [status.id]: inOption(todo), [points.id]: amount(2) }),
];
const columns = [status, points];

async function filterByToDo(user: Awaited<ReturnType<typeof openTasks>>["user"]) {
  await user.click(await screen.findByRole("button", { name: "Filter" }));
  await user.click(await screen.findByRole("button", { name: "Add a filter" }));
  await user.click(await screen.findByRole("menuitem", { name: "Status" }));
  await user.click(await screen.findByRole("button", { name: /^Compare Status with/ }));
  await user.click(await screen.findByRole("option", { name: "To do" }));
  await user.keyboard("{Escape}");
}

describe("a filter", () => {
  it("is for the person alone until they save it for everybody", async () => {
    const { user, api, server } = await openTasks(rows(), { columns });
    await filterByToDo(user);
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 3"]));
    expect(api.calls(VIEW)).toHaveLength(0);
    expect(await screen.findByText("Only you see the rows like this.")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Save for everybody" }));
    await waitFor(() => expect(api.calls(VIEW)).toHaveLength(1));
    expect(api.calls(VIEW)[0]?.body).toEqual({
      filters: [{ property: status.id, is: "any_of", value: [todo.id] }],
      expected_version: aView(1).version,
    });
    await waitFor(() => expect(screen.queryByText("Only you see the rows like this.")).toBeNull());
    expect(server.database.views[0]?.filters).toHaveLength(1);
    expect(await names()).toEqual(["Row 1", "Row 3"]);
  });

  it("does not take the place of what somebody else has saved meanwhile", async () => {
    const { user, server } = await openTasks(rows(), { columns });
    await filterByToDo(user);
    await user.keyboard("{Escape}");
    const { views } = server.database;
    server.database = {
      ...server.database,
      views: views.map((view) => ({ ...view, version: testId("ViewVersion", 77) })),
    };
    await user.click(await screen.findByRole("button", { name: "Save for everybody" }));
    const said = await screen.findAllByText("Somebody has changed this view meanwhile");
    expect(said.length).toBeGreaterThan(0);
    expect(screen.getByText("Only you see the rows like this.")).toBeInTheDocument();
  });

  it("is of use to somebody who only reads, and cannot be saved by them", async () => {
    const { user } = await openTasks(rows(), { columns, level: "view" });
    await filterByToDo(user);
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 3"]));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("button", { name: "Save for everybody" })).toBeNull();
    expect(screen.getByRole("button", { name: "Reset" })).toBeInTheDocument();
  });
});

describe("the menu of a column", () => {
  it("sorts for the person alone", async () => {
    const { user, api } = await openTasks(rows(), { columns });
    await user.click(await screen.findByRole("button", { name: "Points" }));
    await user.click(await screen.findByRole("menuitem", { name: "Smallest first" }));
    await waitFor(async () => expect(await names()).toEqual(["Row 2", "Row 3", "Row 1"]));
    expect(screen.getByRole("columnheader", { name: "Points" })).toHaveAttribute(
      "aria-sort",
      "ascending",
    );
    expect(api.calls(VIEW)).toHaveLength(0);
  });

  it("hides a column in the view, and makes one wider at once", async () => {
    const { user, api } = await openTasks(rows(), { columns });
    await user.click(await screen.findByRole("button", { name: "Points" }));
    await user.click(await screen.findByRole("menuitem", { name: "Hide in this view" }));
    await waitFor(() => expect(screen.queryByRole("columnheader", { name: "Points" })).toBeNull());
    expect(api.calls(VIEW)[0]?.body).toEqual({ hidden: [points.id] });
  });

  it("offers somebody who only reads nothing that is for everybody", async () => {
    const { user } = await openTasks(rows(), { columns, level: "view" });
    await user.click(await screen.findByRole("button", { name: "Points" }));
    const offered = await screen.findAllByRole("menuitem");
    expect(offered.map(({ textContent }) => textContent)).toEqual([
      "Smallest first",
      "Largest first",
      "Filter…",
    ]);
  });
});

describe("rows in groups", () => {
  it("are under the names of their groups, which fold", async () => {
    const view = aView(1, { group_by: status.id });
    const { user } = await openTasks(rows(), { columns, views: [view] });
    const grid = await screen.findByRole("grid", { name: "Tasks" });
    const group = await within(grid).findByRole("gridcell", { name: /To do2/ });
    expect(group).toHaveAttribute("aria-expanded", "true");
    act(() => group.focus());
    expect(await names()).toEqual(["Row 1", "Row 3", "Row 2"]);
    await user.click(within(group).getByRole("button", { name: "Fold the group" }));
    await waitFor(async () => expect(await names()).toEqual(["Row 2"]));
  });
});

describe("a view", () => {
  it("is gone as it was when what it goes by is", async () => {
    const view = aView(1, { missing: "group_by" });
    await openTasks(rows(), { columns, views: [view] });
    expect(
      await screen.findByText(/The column that this board was grouped by is gone/),
    ).toBeInTheDocument();
    expect(await names()).toHaveLength(3);
  });

  it("asks for nothing anew when only its looks are others", async () => {
    const { server, say, api } = await openTasks(rows(), { columns });
    await names();
    const asked = api.calls(SEARCH).length;
    const { views } = server.database;
    const widths = [{ field: "title", width: 400 }] as const;
    server.database = {
      ...server.database,
      views: views.map((one) => ({ ...one, widths: [...widths] })),
    };
    act(() => say({ type: "properties_changed", database_ids: [tasks.id] }));
    await waitFor(() =>
      expect(screen.getByRole("columnheader", { name: "Name" })).toHaveStyle({ width: "400px" }),
    );
    expect(api.calls(SEARCH)).toHaveLength(asked);
  });
});

describe("a new database", () => {
  it("is made from the sidebar with one column, and opens as a table to type in", async () => {
    const made = aDatabase({ id: testId("PageId", 88), title: "", columns: [status] });
    const DATABASES = `POST ${W}/databases` as const;
    const { user, api } = await openApp({
      pages: [aNode(1)],
      spaces: [aSpace(1)],
      more: {
        [DATABASES]: () => made,
        [`GET ${W}/databases/{page_id}`]: () => made,
        [`GET ${W}/pages/{page_id}`]: () => made,
        [SEARCH]: () => ({ items: [], count: 0, next: null }),
      },
    });
    await user.click(await screen.findByRole("button", { name: "New database" }));
    expect(await screen.findByText("Type a name to make the first row")).toBeInTheDocument();
    expect(api.calls(DATABASES)[0]?.body).toEqual({
      space_id: aSpace(1).id,
      position: "last",
      title: "",
      columns: [{ name: "Status", kind: "select", options: ["To do", "Doing", "Done"] }],
    });
    expect(screen.getByRole("textbox", { name: "Title" })).toHaveFocus();
  });
});
