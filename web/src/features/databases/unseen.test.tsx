import { act, configure, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { readDay } from "@/api/days";
import type { MockHandlers } from "@/test/api-mock";
import type { Property, PropertyValue, RelatedPage } from "@/api/types";
import { valueIn } from "@/api/values";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { deferred } from "@/test/deferred";
import { setMediaQuery } from "@/test/dom";
import { drag } from "@/test/drag";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";

import { cellOf, openTasks } from "./testing/open";
import { people, type DatabaseServer } from "@/test/databases/server";
import {
  amount,
  aRow,
  aView,
  doing,
  done,
  due,
  inOption,
  points,
  status,
  tasks,
  todo,
  who,
} from "@/test/databases/things";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const W = "/api/workspaces/{workspace_id}";
const D = `${W}/databases/{page_id}` as const;
const MOVE = `PATCH ${D}/rows/{row_page_id}` as const;
const ROWS = `PATCH ${D}/rows` as const;
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;
const OPTION = `PATCH ${W}/properties/{property_id}/options/{option_id}` as const;
const VIEW = `PATCH ${D}/views/{view_id}` as const;

const first = aRow(1).id;
const stored = (server: DatabaseServer, column: Property, n = 1) =>
  valueIn(server.row(aRow(n).id).values, column.id);
const card = (name: string) => screen.findByRole("button", { name: new RegExp(`^${name}`) });
const column = (name: string) => screen.findByRole("region", { name: new RegExp(`^${name}`) });
const board = (by: Property) => aView(1, { name: "Board", layout: "board", group_by: by.id });

describe("what somebody else has set meanwhile", () => {
  it("stays when a card is let go in another column", async () => {
    const rows = [aRow(1, { [status.id]: inOption(todo) }), aRow(2)];
    const { server, api } = await openTasks(rows, { columns: [status], views: [board(status)] });
    const held = drag(await card("Row 1"));
    held?.over(await column("Done"), { part: 1 });
    server.setValue(first, status, inOption(doing));
    held?.drop();
    expect((await screen.findAllByText("“Row 1” was not moved")).length).toBeGreaterThan(0);
    expect(api.calls(MOVE)[0]?.body).toMatchObject({ expected: { [status.id]: todo.id } });
    expect(stored(server, status)).toEqual(inOption(doing));
    await waitFor(async () => expect(await column("Doing")).toHaveTextContent("Row 1"));
  });

  it("stays when a card with people goes to nobody", async () => {
    const [ana, ben] = people;
    if (ana === undefined || ben === undefined) throw new Error("two people");
    const of = (...those: typeof people): PropertyValue => ({ kind: "person", people: [...those] });
    const rows = [aRow(1, { [who.id]: of(ana) }), aRow(2)];
    const { server } = await openTasks(rows, { columns: [who], views: [board(who)] });
    server.setValue(first, who, of(ana, ben));
    const target = await column("No Who");
    const held = drag(await card("Row 1"));
    held?.over(target, { part: 1 });
    held?.drop();
    expect((await screen.findAllByText("“Row 1” was not moved")).length).toBeGreaterThan(0);
    expect(stored(server, who)).toEqual(of(ana, ben));
  });

  it.each([
    ["one option", status, inOption(todo), ["Doing", "Done"], inOption(done)],
    ["people", who, { kind: "person", people: people.slice(0, 1) }, ["Ben", "No Who"], null],
  ] as const)("is no conflict with one's own move that is still on its way: %s", async (...of) => {
    const [, by, was, ways, last] = of;
    const turn = deferred();
    let server: DatabaseServer | null = null;
    const ben: PropertyValue = { kind: "person", people: people.slice(1, 2) };
    const rows = [aRow(1, { [by.id]: was }), aRow(2, by === who ? { [who.id]: ben } : {})];
    const more: MockHandlers = {
      [MOVE]: async (call) => {
        await turn.promise;
        const answer = await server?.handlers[MOVE]?.(call);
        if (answer === undefined) throw new Error("no answer");
        return answer;
      },
    };
    const app = await openTasks(rows, { columns: [by], views: [board(by)] }, { more });
    ({ server } = app);
    for (const name of ways) {
      const held = drag(await card("Row 1"));
      held?.over(await column(name), { part: 1 });
      held?.drop();
    }
    turn.resolve();
    await waitFor(() => expect(app.api.calls(MOVE)).toHaveLength(2));
    await waitFor(() => expect(stored(app.server, by)).toEqual(last));
    expect(screen.queryByText("“Row 1” was not moved")).toBeNull();
  });

  it("stays when a row is let go on another day", async () => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 10, 12) });
    onTestFinished(() => void vi.useRealTimers());
    const on = (text: string): PropertyValue => {
      const day = readDay(text);
      if (day === null) throw new Error("no day");
      return { kind: "date", day, last_day: null };
    };
    const view = aView(1, { layout: "calendar", date_property: due.id });
    const rows = [aRow(1, { [due.id]: on("2026-12-09") })];
    const { server, api, say } = await openTasks(rows, { columns: [due], views: [view] });
    const held = drag(await screen.findByRole("button", { name: /^Row 1,/ }));
    const day = document.querySelector<HTMLElement>('[data-day="2026-12-11"]');
    if (day === null) throw new Error("no such day");
    held?.over(day, { part: 1 });
    server.setValue(first, due, on("2026-12-20"));
    act(() => say({ type: "values_changed", page_ids: [first] }));
    held?.drop();
    await waitFor(() => expect(api.calls(VALUES)).toHaveLength(1));
    expect(api.calls(VALUES)[0]?.body).toMatchObject({ expected: { [due.id]: "2026-12-09" } });
    expect(await screen.findByRole("list", { name: "Values that are not saved" })).toBeVisible();
    expect(stored(server, due)).toEqual(on("2026-12-20"));
  });

  it("stays when it comes while a paste is still being read", async () => {
    const turn = deferred();
    const made = { id: testId("OptionId", 9), name: "Later", color: "grey" } as const;
    const { server, user, api, say } = await openTasks(
      [aRow(1, { [points.id]: amount(1) }), aRow(2, { [points.id]: amount(2) })],
      { columns: [status, points] },
      {
        more: {
          [`POST ${W}/properties/{property_id}/options`]: async () => {
            await turn.promise;
            return made;
          },
        },
      },
    );
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("{Escape}");
    const cell = await cellOf("Row 1", 1);
    act(() => cell.focus());
    fireEvent.paste(cell, { clipboardData: { getData: () => "Later\t7\nLater\t8" } });
    server.setValue(first, points, amount(50));
    act(() => say({ type: "values_changed", page_ids: [first] }));
    await waitFor(async () => expect(await cellOf("Row 1", 2)).toHaveTextContent("50"));
    turn.resolve();
    await waitFor(() => expect(stored(server, points, 2)).toEqual(amount(8)));
    expect(api.calls(ROWS)[0]?.body).toMatchObject({
      rows: [{ expected: { [points.id]: 1 } }, { expected: { [points.id]: 2 } }],
    });
    expect(await screen.findByRole("list", { name: "Values that are not saved" })).toBeVisible();
    expect(stored(server, points)).toEqual(amount(50));
  });

  it("is what a new name or colour of an option may not replace", async () => {
    const { user, api } = await openTasks(
      [aRow(1)],
      { columns: [status] },
      {
        more: { [OPTION]: () => done },
      },
    );
    await user.click(await screen.findByRole("button", { name: "Status" }));
    await user.click(await screen.findByRole("menuitem", { name: "Edit options…" }));
    const field = await screen.findByRole("textbox", { name: "Name of the option Done" });
    await user.type(field, " now{Enter}");
    await user.click(screen.getByRole("button", { name: /^Colour of Done/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Rose" }));
    await waitFor(() => expect(api.calls(OPTION)).toHaveLength(2));
    expect(api.calls(OPTION).map(({ body }) => body)).toEqual([
      { name: "Done now", expected_name: "Done" },
      { color: "rose", expected_color: "green" },
    ]);
  });
});

describe("what a filter names", () => {
  const goesWith: Property = {
    ...points,
    id: testId("PropertyId", 9),
    name: "Goes with",
    kind: "relation",
    relates_to: tasks.id,
  };
  const far = aNode(300, { title: "Far away" });

  it("stays in it when another page is chosen, also one that the list does not offer", async () => {
    const test = { property: goesWith.id, is: "any_of" as const, value: [far.id] };
    const { user } = await openTasks(
      [aRow(1), aRow(2)],
      { columns: [goesWith], views: [aView(1, { filters: [test] })] },
      { more: { [`GET ${W}/pages`]: () => listOf([far]) } },
    );
    await user.click(await screen.findByRole("button", { name: "Filter (1)" }));
    const things = await screen.findByRole("button", { name: "Compare Goes with with: Far away" });
    await user.click(things);
    expect(await screen.findByRole("option", { name: "Far away" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await user.click(await screen.findByRole("option", { name: "Row 2" }));
    await user.keyboard("{Escape}");
    expect(
      await screen.findByRole("button", { name: "Compare Goes with with: Far away, Row 2" }),
    ).toBeInTheDocument();
  });

  it("is shown with its sign, in the list and in a cell, when it is a database", async () => {
    const other = { ...far, kind: "database" as const };
    const { id, title, icon, kind } = other;
    const { relates_to: _, ...anywhere } = goesWith;
    const pages: RelatedPage[] = [{ id, title, icon, kind, state: "live" }];
    const value: PropertyValue = { kind: "relation", pages, has_hidden: false };
    const { user } = await openTasks(
      [{ ...aRow(1), values: [{ property_id: anywhere.id, name: anywhere.name, value }] }, aRow(2)],
      { columns: [anywhere] },
      { more: { [`GET ${W}/pages`]: () => listOf([other]) } },
    );
    const cell = await cellOf("Row 1", 1);
    expect(cell.querySelector(".lucide-table-2")).toBeInTheDocument();
    await user.click(cell);
    const chosen = await screen.findByRole("option", { name: "Far away" });
    expect(chosen.querySelector(".lucide-table-2")).toBeInTheDocument();
  });

  it("stays in it when nobody here can say who that is", async () => {
    const [ana] = people;
    if (ana === undefined) throw new Error("one person");
    const stranger = testId("UserId", 77);
    const test = { property: who.id, is: "any_of" as const, value: ["me", stranger] };
    const { user, api } = await openTasks(
      [aRow(1, { [who.id]: { kind: "person", people: [ana] } })],
      { columns: [who], views: [aView(1, { filters: [test] })] },
    );
    await user.click(await screen.findByRole("button", { name: "Filter (1)" }));
    await user.click(await screen.findByRole("button", { name: /^Compare Who with/ }));
    await user.click(await screen.findByRole("option", { name: ana.display_name }));
    await user.keyboard("{Escape}{Escape}");
    await user.click(await screen.findByRole("button", { name: "Save for everybody" }));
    await waitFor(() => expect(api.calls(VIEW)).toHaveLength(1));
    expect(api.calls(VIEW)[0]?.body).toMatchObject({
      filters: [{ value: ["me", stranger, ana.user_id] }],
    });
  });
});

describe("a narrow screen", () => {
  it("does not make the names narrower for everybody", async () => {
    setMediaQuery(NARROW_QUERY, true);
    onTestFinished(() => setMediaQuery(NARROW_QUERY, false));
    const { user, api } = await openTasks([aRow(1)], { columns: [points] });
    const head = await screen.findByRole("columnheader", { name: "Name" });
    expect(head).toHaveStyle({ width: "180px" });
    const edge = head.querySelector(".db-edge");
    if (edge === null) throw new Error("no edge");
    fireEvent.pointerDown(edge, { clientX: 100 });
    fireEvent.pointerUp(edge, { clientX: 100 });
    await user.click(screen.getByRole("button", { name: "Name" }));
    const width = await screen.findByRole("menuitem", { name: "Width" });
    act(() => width.focus());
    await user.keyboard("{ArrowRight}");
    await user.click(await screen.findByRole("menuitem", { name: "Wider" }));
    await waitFor(() => expect(api.calls(VIEW)).toHaveLength(1));
    expect(api.calls(VIEW)[0]?.body).toEqual({ widths: [{ field: "title", width: 320 }] });
  });
});

it("stores what is typed while React does everything twice, as in development", async () => {
  configure({ reactStrictMode: true });
  onTestFinished(() => configure({ reactStrictMode: false }));
  const { server, user } = await openTasks([aRow(1, { [points.id]: amount(1) })], {
    columns: [points],
  });
  await user.click(await cellOf("Row 1", 1));
  await user.clear(screen.getByRole("textbox", { name: "Points of Row 1" }));
  await user.keyboard("42{Enter}");
  await waitFor(() => expect(stored(server, points)).toEqual(amount(42)));
});
