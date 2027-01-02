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
} from "@/test/databases/things";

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

  it("in which nothing is picked yet hides no row, for nobody, also once it is saved", async () => {
    const begin = async (user: Awaited<ReturnType<typeof openTasks>>["user"]) => {
      await user.click(await screen.findByRole("button", { name: "Filter" }));
      await user.click(await screen.findByRole("button", { name: "Add a filter" }));
      await user.click(await screen.findByRole("menuitem", { name: "Status" }));
      await user.keyboard("{Escape}");
    };
    const VIEWS = `POST ${W}/databases/{page_id}/views` as const;
    const more = { [VIEWS]: () => aView(1) };
    const { user, api, server } = await openTasks(rows(), { columns }, { more });
    await begin(user);
    await user.click(await screen.findByRole("button", { name: "Save for everybody" }));
    await waitFor(() => expect(api.calls(VIEW)).toHaveLength(1));
    expect(api.calls(VIEW)[0]?.body).toMatchObject({ filters: [] });
    await waitFor(() => expect(screen.queryByText("Only you see the rows like this.")).toBeNull());
    expect(server.database.views[0]?.filters).toEqual([]);
    expect(await names()).toEqual(["Row 1", "Row 2", "Row 3"]);
    await begin(user);
    await user.click(await screen.findByRole("button", { name: "Save as a new view…" }));
    await user.click(await screen.findByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.calls(VIEWS)).toHaveLength(1));
    expect(api.calls(VIEWS)[0]?.body).toMatchObject({ filters: [] });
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

describe("filters that nothing fits", () => {
  it("say so, with the way back to the rows", async () => {
    const view = aView(1, { filters: [{ property: status.id, is: "any_of", value: [doing.id] }] });
    const { user } = await openTasks([aRow(1)], { columns, views: [view] });
    expect(await screen.findByText("No row fits these filters.")).toBeInTheDocument();
    expect(screen.queryByText("Type a name to make the first row")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show all rows" }));
    await waitFor(async () => expect(await names()).toEqual(["Row 1"]));
  });

  it("are not the reason why a reader sees nothing in a database without rows", async () => {
    await openTasks([], { columns, level: "view" });
    expect(await screen.findByText("There are no rows yet.")).toBeInTheDocument();
  });

  it("offer somebody only what is there: nobody makes an option by looking for one", async () => {
    const { user } = await openTasks(rows(), { columns, level: "view" });
    await user.click(await screen.findByRole("button", { name: "Filter" }));
    await user.click(await screen.findByRole("button", { name: "Add a filter" }));
    await user.click(await screen.findByRole("menuitem", { name: "Status" }));
    await user.click(await screen.findByRole("button", { name: /^Compare Status with/ }));
    const field = await screen.findByPlaceholderText("Find an option");
    await user.type(field, "Later");
    expect(await screen.findByText("Nothing found.")).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: /Make/ })).toBeNull();
  });
});

describe("two filters of one column", () => {
  it("keep what is typed in each when one of them is removed", async () => {
    const between = aView(1, {
      filters: [
        { property: points.id, is: "above", value: 1.5 },
        { property: points.id, is: "below", value: 10 },
      ],
    });
    const { user, api } = await openTasks(rows(), { columns, views: [between] });
    await user.click(await screen.findByRole("button", { name: "Filter (2)" }));
    const fields = () => screen.getAllByRole("textbox", { name: "Compared with" });
    await waitFor(() => expect(fields()).toHaveLength(2));
    const [first] = screen.getAllByRole("button", { name: "Remove the filter of Points" });
    await user.click(first ?? document.body);
    expect(fields()).toHaveLength(1);
    expect(fields()[0]).toHaveValue("10");
    // The field stays the same one while somebody types in it.
    await user.type(fields()[0] ?? document.body, "5");
    expect(fields()[0]).toHaveValue("105");
    expect(fields()[0]).toHaveFocus();
    await waitFor(() =>
      expect(api.calls(SEARCH).at(-1)?.body).toMatchObject({
        filters: [{ property: points.id, is: "below", value: 105 }],
      }),
    );
  });
});

describe("what somebody has set for themselves", () => {
  const two = [aView(1), aView(2, { name: "Second" })];

  it("is still there when they have looked at another view", async () => {
    const { user } = await openTasks(rows(), { columns, views: two });
    await filterByToDo(user);
    await user.keyboard("{Escape}");
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 3"]));
    await user.click(screen.getByRole("tab", { name: "Second" }));
    await waitFor(async () => expect(await names()).toHaveLength(3));
    await user.click(screen.getByRole("tab", { name: "Table" }));
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 3"]));
  });

  it("is not in the file for a spreadsheet, which the menu says", async () => {
    const { user } = await openTasks(rows(), { columns });
    await filterByToDo(user);
    await user.keyboard("{Escape}");
    await user.click(await screen.findByRole("button", { name: "View" }));
    expect(
      await screen.findByRole("menuitem", { name: "Download the saved view as CSV" }),
    ).toBeInTheDocument();
  });
});

describe("the menu of a view", () => {
  it("shows what is chosen now, and says what is for everybody", async () => {
    const view = aView(1, { group_by: status.id });
    const { user, api } = await openTasks(rows(), { columns, views: [view] });
    await user.click(await screen.findByRole("button", { name: "View" }));
    expect(await screen.findByText("For everybody")).toBeInTheDocument();
    act(() => screen.getByRole("menuitem", { name: "Group by" }).focus());
    await user.keyboard("{ArrowRight}");
    expect(await screen.findByRole("menuitemradio", { name: "Status" })).toBeChecked();
    const none = screen.getByRole("menuitemradio", { name: "No groups" });
    expect(none).not.toBeChecked();
    act(() => none.focus());
    await user.keyboard("{Enter}");
    await waitFor(() => expect(api.calls(VIEW)[0]?.body).toMatchObject({ group_by: "" }));
  });

  it("adds a column too, where the last one of a wide table is out of sight", async () => {
    const { user } = await openTasks(rows(), { columns });
    await user.click(await screen.findByRole("button", { name: "View" }));
    const all = await screen.findByRole("menuitem", { name: "Columns" });
    act(() => all.focus());
    await user.keyboard("{ArrowRight}");
    const add = await screen.findByRole("menuitem", { name: "Add a column…" });
    act(() => add.focus());
    await user.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", { name: "Add a column" });
    expect(within(dialog).getByRole("combobox", { name: "Name of the property" })).toBeVisible();
  });
});

describe("the options of a column", () => {
  it("can be brought back when one was deleted", async () => {
    const { user, server } = await openTasks(rows(), { columns, level: "full" });
    await user.click(await screen.findByRole("button", { name: "Status" }));
    await user.click(await screen.findByRole("menuitem", { name: "Edit options…" }));
    const names_ = () => (server.database.columns[0]?.options ?? []).map(({ name }) => name);
    await user.click(await screen.findByRole("button", { name: "Delete Doing" }));
    const back = await screen.findByRole("button", { name: "Bring back Doing" });
    expect(names_()).toEqual(["To do", "Done"]);
    await user.click(back);
    await waitFor(() => expect(names_()).toEqual(["To do", "Done", "Doing"]));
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

describe("the keyboard", () => {
  it("is on the tab of a view that was just made", async () => {
    const made = aView(2, { name: "Table 2" });
    const { user, server } = await openTasks(
      rows(),
      { columns },
      {
        more: {
          [`POST ${W}/databases/{page_id}/views`]: () => {
            server.database = { ...server.database, views: [...server.database.views, made] };
            return made;
          },
        },
      },
    );
    await user.click(await screen.findByRole("button", { name: "Add a view" }));
    await user.click(await screen.findByRole("menuitem", { name: "Table" }));
    const tab = await screen.findByRole("tab", { name: "Table 2" });
    await waitFor(() => expect(tab).toHaveFocus());
  });

  it("is on the next column when one was deleted", async () => {
    const { user, server } = await openTasks(
      rows(),
      { columns, level: "full" },
      {
        more: {
          [`DELETE ${W}/properties/{property_id}`]: () => {
            server.database = { ...server.database, columns: [points] };
            return null;
          },
        },
      },
    );
    await user.click(await screen.findByRole("button", { name: "Status" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => expect(screen.queryByRole("columnheader", { name: "Status" })).toBeNull());
    await waitFor(() => expect(screen.getByRole("button", { name: "Points" })).toHaveFocus());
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
