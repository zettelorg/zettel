import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { cellOf, names, openTasks } from "./testing/open";
import { amount, aRow, points } from "./testing/things";

const W = "/api/workspaces/{workspace_id}";
const rows = () => [1, 2, 3, 4].map((n) => aRow(n, { [points.id]: amount(n) }));
const open = () => openTasks(rows(), { columns: [points] });
const menuOf = (name: string) => screen.findByRole("button", { name: `Actions for ${name}` });

describe("moving a row", () => {
  it("moves the one whose menu it is, wherever the keyboard was before", async () => {
    const { user, server } = await open();
    act(() => screen.getByRole("gridcell", { name: "Row 1" }).focus());
    await user.click(await menuOf("Row 3"));
    await user.click(await screen.findByRole("menuitem", { name: "Move up" }));
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 3", "Row 2", "Row 4"]));
    expect(await names()).toEqual(["Row 1", "Row 3", "Row 2", "Row 4"]);
  });

  it("is to be seen at once, each press one place, and is said", async () => {
    const { user, server } = await open();
    act(() => screen.getByRole("gridcell", { name: "Row 1" }).focus());
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(await names()).toEqual(["Row 2", "Row 1", "Row 3", "Row 4"]);
    expect(await screen.findByText("Row 1 is row 2 of 4 now.")).toBeInTheDocument();
    await user.keyboard("{Alt>}{ArrowDown}{ArrowDown}{/Alt}");
    expect(await names()).toEqual(["Row 2", "Row 3", "Row 4", "Row 1"]);
    await waitFor(() => expect(server.titles()).toEqual(["Row 2", "Row 3", "Row 4", "Row 1"]));
    expect(await screen.findByText("Row 1 is row 4 of 4 now.")).toBeInTheDocument();
    expect(document.activeElement).toBe(await cellOf("Row 1", 0));
  });
});

describe("the trash", () => {
  it("takes all rows that are marked, and gives them back from the toast", async () => {
    const { user, server, api } = await open();
    act(() => screen.getByRole("gridcell", { name: "Row 2" }).focus());
    await user.keyboard("{Shift>}{ArrowDown}{/Shift}");
    await user.click(await menuOf("Row 3"));
    await user.click(await screen.findByRole("menuitem", { name: "Move 2 rows to trash" }));
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 4"]));
    expect(api.calls(`POST ${W}/trash`)).toHaveLength(1);
    await user.click((await screen.findAllByRole("button", { name: "Undo" }))[0] ?? document.body);
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]));
  });
});

describe("a row beside its database", () => {
  it("has the menu of the row, closes with Escape, and gives the keyboard back to the row", async () => {
    const { user } = await open();
    await user.click(await screen.findByRole("button", { name: "Open Row 2" }));
    const panel = await screen.findByRole("complementary", { name: "Row" });
    expect(within(panel).getByRole("button", { name: "Actions for Row 2" })).toBeInTheDocument();
    await waitFor(() => expect(panel.contains(document.activeElement)).toBe(true));
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Row" })).toBeNull());
    await waitFor(async () => expect(document.activeElement).toBe(await cellOf("Row 2", 0)));
  });

  it("goes when the row is put in the trash from there", async () => {
    const { user, server } = await open();
    await user.click(await screen.findByRole("button", { name: "Open Row 2" }));
    const panel = await screen.findByRole("complementary", { name: "Row" });
    await user.click(within(panel).getByRole("button", { name: "Actions for Row 2" }));
    await user.click(await screen.findByRole("menuitem", { name: "Move to trash" }));
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 3", "Row 4"]));
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Row" })).toBeNull());
  });
});

it("says the name of a row once, and leaves the names of its buttons out", async () => {
  await open();
  expect(await cellOf("Row 1", 0)).toHaveAccessibleName("Row 1");
});
