import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Property } from "@/api/types";
import { valueIn } from "@/api/values";
import { apiFailure } from "@/test/api-mock";

import { cellOf, cells, names, openTasks, reload } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import {
  amount,
  aRow,
  inOption,
  notes,
  points,
  status,
  todo,
  words,
} from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;
const ROWS = `PATCH ${W}/databases/{page_id}/rows` as const;
const MAKE = `POST ${W}/databases/{page_id}/rows` as const;
const UNSAVED = "Values that are not saved";

const few = (...columns: Property[]) => ({ columns });
const rows = (count: number) =>
  Array.from({ length: count }, (_, n) => aRow(n + 1, { [points.id]: amount(n + 1) }));
const stored = (server: DatabaseServer, n: number, column: Property) =>
  valueIn(server.row(aRow(n).id).values, column.id);

type User = Awaited<ReturnType<typeof openTasks>>["user"];

/** Marks a cell without writing in it. */
async function mark(user: User, name: string, column: number): Promise<HTMLElement> {
  await user.click(await cellOf(name, column));
  await user.keyboard("{Escape}");
  const cell = await cellOf(name, column);
  act(() => cell.focus());
  return cell;
}
const paste = (at: HTMLElement, text: string) =>
  fireEvent.paste(at, { clipboardData: { getData: () => text } });

describe("a paste", () => {
  it("goes into rows that have not been read yet, and makes none in their place", async () => {
    const { user, server, api } = await openTasks(rows(250), few(points));
    const cell = await mark(user, "Row 1", 1);
    paste(cell, Array.from({ length: 200 }, (_, n) => String(1000 + n)).join("\n"));
    await waitFor(() => expect(stored(server, 200, points)).toEqual(amount(1199)));
    expect(stored(server, 201, points)).toEqual(amount(201));
    expect(api.calls(MAKE)).toHaveLength(0);
    expect(server.titles()).toHaveLength(250);
  });

  it("leaves out only the cell whose option cannot be made, and says why", async () => {
    const { user, server } = await openTasks(
      rows(3),
      {
        ...few(status, points),
      },
      {
        more: {
          [`POST ${W}/properties/{property_id}/options`]: () =>
            apiFailure("conflict", { message: "there are 500 options" }),
        },
      },
    );
    const cell = await mark(user, "Row 1", 1);
    paste(cell, "To do\t7\nLater\t8\nTo do\t9");
    await waitFor(() => expect(stored(server, 3, points)).toEqual(amount(9)));
    expect(stored(server, 1, status)).toEqual(inOption(todo));
    expect(stored(server, 2, status)).toBeNull();
    expect(stored(server, 2, points)).toEqual(amount(8));
    expect((await screen.findAllByText("One cell was not pasted")).length).toBeGreaterThan(0);
    expect(
      screen.getAllByText(/The option “Later” could not be made. There are 500 options/).length,
    ).toBeGreaterThan(0);
  });

  it("makes a row of one name on the line for a new one", async () => {
    const { user, server } = await openTasks(rows(2), few(points));
    act(() => screen.getByRole("gridcell", { name: "2" }).focus());
    await user.keyboard("{ArrowDown}");
    const line = screen.getByRole("gridcell", { name: "New row: type its name" });
    expect(line).toHaveFocus();
    paste(line, "Buy milk");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 2", "Buy milk"]));
  });

  it("does nothing without a text, as with a picture in the clipboard", async () => {
    const { user, server, api } = await openTasks(rows(2), few(points));
    paste(await mark(user, "Row 1", 0), "");
    paste(await mark(user, "Row 1", 1), "");
    paste(await mark(user, "Row 1", 0), "\t7");
    await waitFor(() => expect(stored(server, 1, points)).toEqual(amount(7)));
    expect(server.titles()).toEqual(["Row 1", "Row 2"]);
    expect(api.calls(VALUES)).toHaveLength(1);
  });

  it("makes new rows one after the other in their order, and one undo takes them all back", async () => {
    const { user, server, api } = await openTasks(rows(1), few(points));
    const cell = await mark(user, "Row 1", 0);
    paste(cell, ["One\t1", "Two\t2", "Three\t3", "Four\t4"].join("\n"));
    await waitFor(() => expect(server.titles()).toEqual(["One", "Two", "Three", "Four"]));
    expect(api.calls(MAKE).map(({ body }) => body)).toMatchObject([
      { title: "Two" },
      { title: "Three" },
      { title: "Four" },
    ]);
    await waitFor(async () => expect(await names()).toEqual(["One", "Two", "Three", "Four"]));
    act(() => screen.getByRole("gridcell", { name: "One" }).focus());
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1"]));
    expect(api.calls(`POST ${W}/trash`)).toHaveLength(1);
  });

  it("offers to go on after 200 new rows, and says so before anybody has to count", async () => {
    const { user, server } = await openTasks(rows(1), few(points));
    const cell = await mark(user, "Row 1", 0);
    paste(cell, Array.from({ length: 204 }, (_, n) => `Task ${n}`).join("\n"));
    const [more] = await screen.findAllByRole("button", { name: "Paste the next 3" });
    await waitFor(() => expect(server.titles()).toHaveLength(201));
    if (more === undefined) throw new Error("no way on");
    await user.click(more);
    await waitFor(() => expect(server.titles()).toHaveLength(204));
    expect(server.titles().at(-1)).toBe("Task 203");
  });

  it("stores the other rows when somebody has changed one of them, and shows that one", async () => {
    const { user, server, api } = await openTasks(rows(3), few(points));
    const cell = await mark(user, "Row 1", 1);
    server.setValue(aRow(2).id, points, amount(99));
    paste(cell, "10\n20\n30");
    const list = await screen.findByRole("list", { name: UNSAVED });
    expect(list).toHaveTextContent(/Points of Row 2, somebody else put “99” there. Yours is “20”/);
    expect(list.children).toHaveLength(1);
    expect(stored(server, 1, points)).toEqual(amount(10));
    expect(stored(server, 3, points)).toEqual(amount(30));
    expect(api.calls(ROWS)).toHaveLength(1);
  });

  it("keeps a text that is too long, and says how much room there is", async () => {
    const { user, server } = await openTasks(rows(1), few(notes));
    await user.click(await cellOf("Row 1", 1));
    const field = screen.getByRole("textbox", { name: "Notes of Row 1" });
    fireEvent.change(field, { target: { value: "a".repeat(5000) } });
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "There is room for 2,000 characters, and this has 5,000.",
    );
    expect(field).toHaveValue("a".repeat(5000));
    expect(stored(server, 1, notes)).toBeNull();
  });
});

describe("a copy", () => {
  it("has all that is marked, or nothing and a word about it", async () => {
    const { user } = await openTasks(rows(250), few(points));
    const cell = await mark(user, "Row 1", 0);
    const setData = (_type: string, text: string) => copied.push(text);
    const copied: string[] = [];
    await user.keyboard("{Control>}{Shift>}{End}{/Shift}{/Control}");
    const copy = () =>
      fireEvent.copy(document.activeElement ?? cell, { clipboardData: { setData } });
    copy();
    expect(copied).toEqual([]);
    expect((await screen.findAllByText("Nothing was copied yet")).length).toBeGreaterThan(0);
    await waitFor(() => {
      copy();
      expect(copied).toHaveLength(1);
    });
    expect(copied[0]?.split("\n")).toHaveLength(250);
  });
});

describe("what was pasted and not stored", () => {
  it("is there again after a reload", async () => {
    const away = { [ROWS]: () => apiFailure("internal"), [VALUES]: () => apiFailure("internal") };
    const { user, unmount } = await openTasks(rows(2), few(notes, points), { more: away });
    paste(await mark(user, "Row 1", 1), "Ask Ana\t8\nAsk Ben\t9");
    expect((await screen.findByRole("list", { name: UNSAVED })).children).toHaveLength(4);
    unmount();
    await reload();
    const { user: later, server } = await openTasks(rows(2), few(notes, points));
    const list = await screen.findByRole("list", { name: UNSAVED });
    await waitFor(() => expect(list.children).toHaveLength(4));
    for (const button of screen.getAllByRole("button", { name: /^Save (?:it|again)$/ }))
      await later.click(button);
    await waitFor(() => expect(stored(server, 2, notes)).toEqual(words("Ask Ben")));
    await waitFor(async () => expect(await cells()).toContainEqual(["Row 1", "Ask Ana", "8"]));
  });
});
