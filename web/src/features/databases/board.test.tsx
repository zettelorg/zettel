import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { valueIn } from "@/api/values";
import { apiFailure } from "@/test/api-mock";
import { drag } from "@/test/drag";

import { openTasks } from "./testing/open";
import { people } from "@/test/databases/server";
import {
  aRow,
  aView,
  amount,
  doing,
  done,
  inOption,
  isPaid,
  points,
  status,
  todo,
  who,
} from "@/test/databases/things";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const MOVE = "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}";
const board = aView(1, { name: "Board", layout: "board", group_by: status.id });
const cards = () => [
  aRow(1, { [status.id]: inOption(todo), [points.id]: amount(3) }),
  aRow(2, { [status.id]: inOption(todo) }),
  aRow(3, { [status.id]: inOption(doing) }),
];
const row = (n: number) => aRow(n).id;

const column = (name: string) => screen.findByRole("region", { name: new RegExp(`^${name}`) });
const card = (name: string) => screen.findByRole("button", { name: new RegExp(`^${name}`) });
const inColumn = async (name: string) =>
  within(await column(name))
    .queryAllByRole("button", { name: /^Row/ })
    .map(({ textContent }) => textContent.slice(0, 5));

const open = (changes = {}) =>
  openTasks(cards(), { columns: [status, points], views: [board], ...changes });

it("calls the columns of a checkbox by what they mean", async () => {
  const byPaid = aView(1, { layout: "board", group_by: isPaid.id });
  const { user } = await openTasks(
    [aRow(1, { [isPaid.id]: { kind: "checkbox", ticked: false } })],
    { views: [byPaid] },
  );
  expect(await column("Not Paid, 1")).toBeInTheDocument();
  expect(await column("Paid, 0")).toBeInTheDocument();
  act(() => screen.getByRole("button", { name: /^Row 1/ }).focus());
  await user.keyboard(" ");
  expect(await screen.findByText("Row 1 is picked up, in Not Paid.")).toBeInTheDocument();
});

describe("a board", () => {
  it("has a column for each option, also an empty one, and one for the rows without", async () => {
    await open();
    expect(await inColumn("To do")).toEqual(["Row 1", "Row 2"]);
    expect(await inColumn("Doing")).toEqual(["Row 3"]);
    expect(await inColumn("Done")).toEqual([]);
    expect(await column("No Status")).toBeInTheDocument();
    expect(await card("Row 1")).toHaveTextContent("Row 1Points3");
  });

  it("takes a dragged card to its new column and place with one request, and back with one undo", async () => {
    const { user, api, server } = await open();
    const held = drag(await card("Row 1"));
    held?.over(await card("Row 3"), { part: 1 });
    held?.drop();
    expect(await inColumn("Doing")).toEqual(["Row 3", "Row 1"]);
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect(api.calls(MOVE)[0]).toMatchObject({
      path: { row_page_id: row(1) },
      body: { values: { [status.id]: doing.id }, after_page_id: row(3) },
    });
    await waitFor(() =>
      expect(valueIn(server.row(row(1)).values, status.id)).toEqual(inOption(doing)),
    );
    expect(await inColumn("Doing")).toEqual(["Row 3", "Row 1"]);
    expect(await inColumn("To do")).toEqual(["Row 2"]);
    act(() => screen.getByRole("button", { name: /^Row 2/ }).focus());
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(async () => expect(await inColumn("To do")).toEqual(["Row 1", "Row 2"]));
    expect(await inColumn("Doing")).toEqual(["Row 3"]);
    expect(api.calls(MOVE)).toHaveLength(2);
    expect(valueIn(server.row(row(1)).values, status.id)).toEqual(inOption(todo));
  });

  it("puts a card back that the server does not let go, and says so", async () => {
    const { api } = await openTasks(
      cards(),
      { columns: [status], views: [board] },
      { more: { [MOVE]: () => apiFailure("forbidden", { message: "you may not" }) } },
    );
    const held = drag(await card("Row 1"));
    held?.over(await column("Done"), { part: 1 });
    held?.drop();
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect((await screen.findAllByText("“Row 1” was not moved")).length).toBeGreaterThan(0);
    await waitFor(async () => expect(await inColumn("To do")).toEqual(["Row 1", "Row 2"]));
  });

  it("is moved with the keys as well, and says where the card is", async () => {
    const { user, api } = await open();
    const first = await card("Row 1");
    act(() => first.focus());
    await user.keyboard(" {ArrowRight}{ArrowDown}");
    expect(await inColumn("Doing")).toEqual(["Row 3", "Row 1"]);
    expect(await screen.findByText("Doing, place 2.")).toBeInTheDocument();
    expect(document.activeElement).toHaveTextContent("Row 1");
    expect(api.calls(MOVE)).toHaveLength(0);
    await user.keyboard(" ");
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect(api.calls(MOVE)[0]).toMatchObject({ body: { after_page_id: row(3) } });
  });

  it("puts a card back with Escape", async () => {
    const { user, api } = await open();
    const first = await card("Row 1");
    act(() => first.focus());
    await user.keyboard(" {ArrowRight}{Escape}");
    expect(await inColumn("To do")).toEqual(["Row 1", "Row 2"]);
    expect(api.calls(MOVE)).toHaveLength(0);
  });

  it("does not move under a card that is carried, and has what others changed when it is let go", async () => {
    const { server, say, api } = await open();
    const held = drag(await card("Row 1"));
    held?.over(await card("Row 2"), { part: 1 });
    server.setValue(row(2), status, inOption(done));
    act(() => say({ type: "values_changed", page_ids: [row(2)] }));
    // It is known here by now, and is not shown yet.
    const SEARCH = "POST /api/workspaces/{workspace_id}/databases/{page_id}/search";
    await waitFor(() => expect(api.calls(SEARCH).at(-1)?.body).toHaveProperty("page_ids"));
    expect(await inColumn("To do")).toEqual(["Row 1", "Row 2"]);
    held?.cancel();
    await waitFor(async () => expect(await inColumn("Done")).toEqual(["Row 2"]));
  });

  it("takes one person off a card with several, and leaves the others", async () => {
    const [ana, ben, cy] = people;
    if (ana === undefined || ben === undefined || cy === undefined) throw new Error("three people");
    const both = aRow(1, { [who.id]: { kind: "person", people: [ana, ben] } });
    const byPerson = aView(1, { layout: "board", group_by: who.id });
    const ofCy = aRow(2, { [who.id]: { kind: "person", people: [cy] } });
    const setup = { columns: [who], views: [byPerson] };
    const { api, server } = await openTasks([both, ofCy], setup);
    const ofAna = await column("Ana");
    const held = drag(within(ofAna).getByRole("button", { name: /^Row 1/ }));
    held?.over(await column("Cy"), { part: 1 });
    held?.drop();
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect(api.calls(MOVE)[0]).toMatchObject({
      body: { add: { [who.id]: [cy.user_id] }, remove: { [who.id]: [ana.user_id] } },
    });
    await waitFor(() =>
      expect(valueIn(server.row(row(1)).values, who.id)).toEqual({
        kind: "person",
        people: [ben, cy],
      }),
    );
    expect(await inColumn("Ben")).toEqual(["Row 1"]);
    await waitFor(async () => expect(await inColumn("Cy")).toHaveLength(2));
  });

  it("has nothing to carry for somebody who only reads", async () => {
    const { user, api } = await open({ level: "view" });
    const first = await card("Row 1");
    expect(drag(first)).toBeNull();
    act(() => first.focus());
    await user.keyboard(" ");
    expect(api.calls(MOVE)).toHaveLength(0);
    expect(screen.queryByRole("button", { name: "New card" })).toBeNull();
  });
});
