import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Property } from "@/api/types";
import { valueIn } from "@/api/values";
import { apiFailure } from "@/test/api-mock";

import { cellOf, cells, names, openTasks, reload, theTable } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import {
  amount,
  aRow,
  aView,
  doing,
  done,
  inOption,
  notes,
  points,
  status,
  tasks,
  todo,
  words,
} from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;

/** Only some columns, so that a test can count them. */
const few = (...columns: Property[]) => ({ columns });

const three = () => [
  aRow(1, { [status.id]: inOption(todo), [points.id]: amount(3) }),
  aRow(2, { [status.id]: inOption(doing), [points.id]: amount(2) }),
  aRow(3, { [points.id]: amount(1) }),
];
const row = (n: number) => aRow(n).id;
/** What the server has in a cell. */
const stored = (server: DatabaseServer, n: number, column: Property) =>
  valueIn(server.row(row(n)).values, column.id);

describe("a table", () => {
  it("has a row for each page and a column for each property, and says how many", async () => {
    await openTasks(three(), few(status, points));
    expect(await cells()).toEqual([
      ["Row 1", "To do", "3"],
      ["Row 2", "Doing", "2"],
      ["Row 3", "", "1"],
      ["New row"],
    ]);
    const table = await theTable();
    expect(table).toHaveAttribute("aria-rowcount", "5");
    expect(table).toHaveAttribute("aria-colcount", "4");
    const headers = within(table).getAllByRole("columnheader");
    expect(headers.map(({ textContent }) => textContent)).toEqual(["Name", "Status", "Points", ""]);
  });

  it("invites to type where there is no row yet, and never shows an empty grid", async () => {
    const { user, server } = await openTasks([], few(status));
    await user.click(await screen.findByText("Type a name to make the first row"));
    await user.keyboard("Order seeds{Enter}Dig beds{Enter}");
    await waitFor(() => expect(server.titles()).toEqual(["Order seeds", "Dig beds"]));
    expect(await names()).toEqual(["Order seeds", "Dig beds"]);
    // The next one can be typed at once.
    expect(document.activeElement).toHaveAccessibleName("New row: type its name");
  });

  it("goes on in the row that was just typed, with Tab, before the server has made it", async () => {
    const { user, server } = await openTasks([], few(notes));
    await user.click(await screen.findByText("Type a name to make the first row"));
    await user.keyboard("Order seeds{Tab}By Friday{Enter}");
    await waitFor(() => expect(server.titles()).toEqual(["Order seeds"]));
    await waitFor(() =>
      expect(server.search({}).items[0]?.values[0]?.value).toEqual(words("By Friday")),
    );
  });
});

describe("the keyboard in a table", () => {
  it("types over a cell, stores it with Enter and goes down", async () => {
    const { user, api } = await openTasks(three(), few(status, points));
    await user.click(await cellOf("Row 1", 0));
    await user.keyboard("{Escape}{ArrowRight}{ArrowRight}42{Enter}");
    await waitFor(() => expect(api.calls(VALUES)).toHaveLength(1));
    expect(api.calls(VALUES)[0]).toMatchObject({
      path: { page_id: row(1) },
      body: { values: { [points.id]: 42 }, expected: { [points.id]: 3 } },
    });
    expect(await cells()).toContainEqual(["Row 1", "To do", "42"]);
    expect(document.activeElement).toBe(await cellOf("Row 2", 2));
  });

  it("gives up what was typed with Escape", async () => {
    const { user, api } = await openTasks(three(), few(points));
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("99{Escape}");
    expect(document.activeElement).toBe(await cellOf("Row 1", 1));
    expect(await cells()).toContainEqual(["Row 1", "3"]);
    expect(api.calls(VALUES)).toHaveLength(0);
  });

  it("says why a text is no number, and keeps it in the field", async () => {
    const { user, api } = await openTasks(three(), few(points));
    await user.click(await cellOf("Row 1", 1));
    await user.clear(screen.getByRole("textbox", { name: "Points of Row 1" }));
    await user.keyboard("many{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("“many” is no number.");
    expect(screen.getByRole("textbox", { name: "Points of Row 1" })).toHaveValue("many");
    expect(api.calls(VALUES)).toHaveLength(0);
  });

  it("chooses an option by its first letters", async () => {
    const { user, server } = await openTasks(three(), few(status));
    await user.click(await cellOf("Row 3", 1));
    await user.keyboard("don{Enter}");
    await waitFor(() => expect(stored(server, 3, status)).toEqual(inOption(done)));
    expect(await cells()).toContainEqual(["Row 3", "Done"]);
  });

  it("leaves the table behind the last cell of a row, and comes back to where it was", async () => {
    const { user } = await openTasks(three(), few(points));
    act(() => screen.getByRole("gridcell", { name: "Row 1" }).focus());
    await user.keyboard("{ArrowDown}{Tab}");
    expect(document.activeElement).toBe(await cellOf("Row 2", 1));
    await user.keyboard("{Tab}");
    expect((await theTable()).contains(document.activeElement)).toBe(false);
  });

  it("empties what is marked as one change, and takes it back with one undo", async () => {
    const { user, server, api } = await openTasks(three(), few(status, points));
    act(() => screen.getAllByRole("gridcell", { name: "Doing" })[0]?.focus());
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("{Escape}{Shift>}{ArrowDown}{ArrowRight}{/Shift}{Delete}");
    const MANY = `PATCH ${W}/databases/{page_id}/rows` as const;
    await waitFor(() => expect(api.calls(MANY)).toHaveLength(1));
    expect((await cells()).slice(0, 2)).toEqual([
      ["Row 1", "", ""],
      ["Row 2", "", ""],
    ]);
    await waitFor(() => expect(stored(server, 1, status)).toBeNull());
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(() => expect(api.calls(MANY)).toHaveLength(2));
    expect((await cells()).slice(0, 2)).toEqual([
      ["Row 1", "To do", "3"],
      ["Row 2", "Doing", "2"],
    ]);
  });
});

describe("the menu of a row", () => {
  it("opens with a key, and puts the row in the trash, from where undo brings it back", async () => {
    const { user, server } = await openTasks(three(), few(points));
    act(() => screen.getByRole("gridcell", { name: /^Row 1/ }).focus());
    await user.keyboard("{Shift>}{F10}{/Shift}");
    await user.click(await screen.findByRole("menuitem", { name: "Move to trash" }));
    await waitFor(() => expect(server.titles()).toEqual(["Row 2", "Row 3"]));
    await waitFor(async () => expect(await names()).toEqual(["Row 2", "Row 3"]));
    // The keyboard is in the row that has taken its place.
    await waitFor(() => expect(document.activeElement).toHaveTextContent("Row 2"));
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 2", "Row 3"]));
  });
});

describe("cells from a spreadsheet", () => {
  const paste = (at: HTMLElement, text: string) => {
    act(() => at.focus());
    fireEvent.paste(at, { clipboardData: { getData: () => text } });
  };

  it("go over the cells from the marked one on, and into new rows", async () => {
    const { server, user } = await openTasks(three().slice(0, 2), few(status, points));
    await user.click(await cellOf("Row 2", 1));
    await user.keyboard("{Escape}{ArrowLeft}");
    paste(await cellOf("Row 2", 0), "Second\tDone\t7\nThird\tTo do\t1,5\n");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Second", "Third"]));
    await waitFor(async () =>
      expect(await cells()).toEqual([
        ["Row 1", "To do", "3"],
        ["Second", "Done", "7"],
        ["Third", "To do", "1.5"],
        ["New row"],
      ]),
    );
  });

  it("say which of them went nowhere", async () => {
    const { user } = await openTasks(three(), few(points));
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("{Escape}");
    paste(await cellOf("Row 1", 1), "4\nmany\n6");
    expect((await screen.findAllByText("One cell was not pasted")).length).toBeGreaterThan(0);
    await waitFor(async () => expect(await cells()).toContainEqual(["Row 3", "6"]));
    expect(await cells()).toContainEqual(["Row 2", "2"]);
  });
});

describe("a value that somebody has typed", () => {
  it("is told of what somebody else wrote there meanwhile, and can still be stored", async () => {
    const { user, server } = await openTasks(three(), few(points));
    await user.click(await cellOf("Row 1", 1));
    server.setValue(row(1), points, amount(8));
    await user.clear(screen.getByRole("textbox", { name: "Points of Row 1" }));
    await user.keyboard("5{Enter}");
    const list = await screen.findByRole("list", { name: "Values that are not saved" });
    expect(list).toHaveTextContent(
      "While you were writing in Points of Row 1, somebody else put “8” there. Yours is “5”.",
    );
    await waitFor(async () => expect(await cells()).toContainEqual(["Row 1", "8"]));
    await user.click(within(list).getByRole("button", { name: "Use mine" }));
    await waitFor(async () => expect(await cells()).toContainEqual(["Row 1", "5"]));
    expect(stored(server, 1, points)).toEqual(amount(5));
    expect(screen.queryByRole("list", { name: "Values that are not saved" })).toBeNull();
  });

  it("stays in sight when the server does not take it, and is there again after a reload", async () => {
    const broken = { [VALUES]: () => apiFailure("internal") };
    const { user, unmount } = await openTasks(three(), few(points), { more: broken });
    await user.click(await cellOf("Row 1", 1));
    await user.clear(screen.getByRole("textbox", { name: "Points of Row 1" }));
    await user.keyboard("5{Enter}");
    const isLost = "We don’t know if “5” was saved in Points of Row 1: the server did not answer.";
    expect(
      await screen.findByText((_, at) => at?.tagName === "SPAN" && at.textContent === isLost),
    ).toBeInTheDocument();
    unmount();
    await reload();
    const { server, user: later } = await openTasks(three(), few(points));
    const list = await screen.findByRole("list", { name: "Values that are not saved" });
    expect(list).toHaveTextContent("We don’t know if “5” was saved in Points of Row 1");
    await later.click(within(list).getByRole("button", { name: "Save again" }));
    await waitFor(() => expect(stored(server, 1, points)).toEqual(amount(5)));
  });
});

describe("what others change", () => {
  it("appears without a reload: values, new rows and rows that go", async () => {
    const { server, say } = await openTasks(three(), few(points));
    await cells();
    server.setValue(row(2), points, amount(50));
    server.rows.delete(row(3));
    server.rows.set(row(4), { row: aRow(4, { [points.id]: amount(9) }), at: 0 });
    act(() => {
      say({ type: "values_changed", page_ids: [row(2)] });
      say({ type: "pages_removed", page_ids: [row(3)] });
      say({ type: "pages_changed", page_ids: [row(4)] });
    });
    await waitFor(async () =>
      expect(await cells()).toEqual([["Row 4", "9"], ["Row 1", "3"], ["Row 2", "50"], ["New row"]]),
    );
  });

  it("never moves the row that somebody is in, and puts it in its place when they leave it", async () => {
    const byPoints = aView(1, { sorts: [{ property: points.id, direction: "ascending" }] });
    const { user } = await openTasks(three(), { ...few(points), views: [byPoints] });
    expect(await names()).toEqual(["Row 3", "Row 2", "Row 1"]);
    await user.click(await cellOf("Row 3", 1));
    await user.clear(screen.getByRole("textbox", { name: "Points of Row 3" }));
    await user.keyboard("9{Tab}");
    await waitFor(async () => expect(await cells()).toContainEqual(["Row 3", "9"]));
    act(() => screen.getByRole("gridcell", { name: "Row 3" }).focus());
    expect(await names()).toEqual(["Row 3", "Row 2", "Row 1"]);
    await user.keyboard("{ArrowDown}");
    await waitFor(async () => expect(await names()).toEqual(["Row 2", "Row 1", "Row 3"]));
  });
});

describe("somebody who can only read", () => {
  it("sees the rows, and finds nothing that changes one", async () => {
    const { user, api } = await openTasks(three(), {
      ...few(status, points),
      level: "view",
    });
    expect(await cells()).toHaveLength(3);
    expect(await theTable()).toHaveAttribute("aria-readonly", "true");
    act(() => screen.getByRole("gridcell", { name: "3" }).focus());
    await user.keyboard("9{Enter}{Delete}{Control>}z{/Control}");
    expect(within(await theTable()).queryByRole("textbox")).toBeNull();
    for (const name of ["New row", "Add a column", "Add a view"]) {
      expect(screen.queryByRole("button", { name })).toBeNull();
    }
    const changes = [VALUES, `POST ${W}/databases/{page_id}/rows`] as const;
    for (const route of changes) expect(api.calls(route)).toHaveLength(0);
    expect(tasks.title).toBe("Tasks");
  });
});
