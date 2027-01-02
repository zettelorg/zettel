import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { setClientHeight } from "@/test/dom";
import { drag } from "@/test/drag";
import { apiFailure } from "@/test/api-mock";
import { valueIn } from "@/api/values";

import { cellOf, names, openTasks, theTable } from "./testing/open";
import {
  amount,
  aRow,
  aView,
  doing,
  done,
  inOption,
  points,
  status,
  todo,
} from "@/test/databases/things";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const W = "/api/workspaces/{workspace_id}";
const MOVE = `PATCH ${W}/databases/{page_id}/rows/{row_page_id}` as const;
const id = (n: number) => aRow(n).id;
const four = () =>
  [1, 2, 3, 4].map((n) =>
    aRow(n, { [points.id]: amount(5 - n), [status.id]: inOption(n < 3 ? todo : done) }),
  );
const grouped = aView(1, { group_by: status.id });
const byPoints = [{ property: points.id, direction: "ascending" }] as const;

async function open(changes: Parameters<typeof openTasks>[1] = {}, more: MockHandlers = {}) {
  const app = await openTasks(four(), { columns: [status, points], ...changes }, { more });
  // All of it is in view.
  const around = (await theTable()).parentElement;
  if (around !== null) act(() => setClientHeight(around, 800));
  return app;
}
const handle = (name: string) => cellOf(name, 0);
/** The line of a row, or of a group by the text in it. */
const lineOf = async (text: RegExp | string) => {
  const line = (await theTable()).querySelectorAll<HTMLElement>('[role="row"]');
  const found = [...line].find(({ textContent }) =>
    typeof text === "string" ? textContent.startsWith(text) : text.test(textContent),
  );
  if (found === undefined) throw new Error(`no line with ${String(text)}`);
  return found;
};
const marked = () =>
  [...document.querySelectorAll("[data-drop]")].map((line) => [
    line.textContent.slice(0, 5),
    line.getAttribute("data-drop"),
  ]);

describe("a row that is dragged", () => {
  it("stays where it is, with a line where it would go, and is there with one request", async () => {
    const { api, server } = await open();
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("Row 3"), { part: 1 });
    expect(marked()).toEqual([["Row 3", "below"]]);
    expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]);
    held?.drop();
    expect(marked()).toEqual([]);
    expect(await names()).toEqual(["Row 2", "Row 3", "Row 1", "Row 4"]);
    await waitFor(() => expect(server.titles()).toEqual(["Row 2", "Row 3", "Row 1", "Row 4"]));
    expect(api.calls(MOVE).map(({ body }) => body)).toEqual([{ after_page_id: id(3) }]);
    expect(await screen.findByText("Row 1 is row 3 of 4 now.")).toBeInTheDocument();
    expect(await handle("Row 1")).toHaveFocus();
  });

  it("goes back with one undo, and nowhere when it is let go where it was or given up", async () => {
    const { user, api, server } = await open();
    const own = drag(await handle("Row 2"));
    own?.over(await lineOf("Row 1"), { part: 1 });
    own?.drop();
    const given = drag(await handle("Row 2"));
    given?.over(await lineOf("Row 4"), { part: 1 });
    given?.cancel();
    expect(api.calls(MOVE)).toHaveLength(0);
    expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]);
    const held = drag(await handle("Row 4"));
    held?.over(await lineOf("Row 1"), { part: 0 });
    held?.drop();
    await waitFor(() => expect(server.titles()).toEqual(["Row 4", "Row 1", "Row 2", "Row 3"]));
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]));
    expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]);
  });

  it("goes to the end over the line for a new row", async () => {
    const { api } = await open();
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("New row"), { part: 1 });
    held?.drop();
    expect(await names()).toEqual(["Row 2", "Row 3", "Row 4", "Row 1"]);
    await waitFor(() => expect(api.calls(MOVE)[0]?.body).toEqual({ position: "last" }));
  });

  it("has nothing moved under it by others, and holds the tab until it is stored", async () => {
    const turn = deferred();
    const app = await open(
      {},
      {
        [MOVE]: async (call) => {
          await turn.promise;
          return app.server.handlers[MOVE]?.(call) ?? apiFailure("internal");
        },
      },
    );
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("Row 2"), { part: 1 });
    app.server.rows.delete(id(4));
    act(() => app.say({ type: "pages_removed", page_ids: [id(4)] }));
    held?.over(await lineOf("Row 3"), { part: 1 });
    held?.drop();
    expect((await names()).slice(0, 3)).toEqual(["Row 2", "Row 3", "Row 1"]);
    const leaving = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(leaving);
    expect(leaving.defaultPrevented).toBe(true);
    turn.resolve();
    await waitFor(async () => expect(await names()).toEqual(["Row 2", "Row 3", "Row 1"]));
  });

  it("is back, and that is said, when the server does not let it go", async () => {
    await open({}, { [MOVE]: () => apiFailure("forbidden", { message: "you may not" }) });
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("Row 3"), { part: 1 });
    held?.drop();
    expect((await screen.findAllByText("“Row 1” was not moved")).length).toBeGreaterThan(0);
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]));
  });

  it("is none that somebody may only read, and has no field open", async () => {
    const [first, ...rest] = four();
    if (first === undefined) throw new Error("no row");
    const { user } = await openTasks([{ ...first, level: "view" }, ...rest], {
      columns: [points],
    });
    expect(drag(await handle("Row 1"))).toBeNull();
    const second = await handle("Row 2");
    await user.click(second);
    expect(screen.getByRole("textbox", { name: "Name of Row 2" })).toHaveFocus();
    expect(drag(second)).toBeNull();
  });
});

describe("a row that is dragged among groups", () => {
  it("gets the value of the group and its place there, as one request", async () => {
    const { api, server } = await open({ views: [grouped] });
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("Row 3"), { part: 1 });
    held?.drop();
    expect(await names()).toEqual(["Row 2", "Row 3", "Row 1", "Row 4"]);
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect(api.calls(MOVE)[0]?.body).toEqual({
      values: { [status.id]: done.id },
      expected: { [status.id]: todo.id },
      after_page_id: id(3),
    });
    await waitFor(() =>
      expect(valueIn(server.row(id(1)).values, status.id)).toEqual(inOption(done)),
    );
    expect(await screen.findByText("Row 1 is in Done now.")).toBeInTheDocument();
  });

  it("goes to the top of a group by its name, also of one that is folded", async () => {
    const { server } = await open({ views: [{ ...grouped, folded: [doing.id] }] });
    const held = drag(await handle("Row 2"));
    held?.over(await lineOf(/^Doing/), { part: 1 });
    expect(marked()).toEqual([["Doing", "into"]]);
    held?.drop();
    expect(await names()).toEqual(["Row 1", "Row 3", "Row 4"]);
    await waitFor(() =>
      expect(valueIn(server.row(id(2)).values, status.id)).toEqual(inOption(doing)),
    );
  });
});

describe("several rows that are marked", () => {
  const TOGETHER = `POST ${W}/pages/move` as const;
  const mark = async (from: string, to: string, user: Awaited<ReturnType<typeof open>>["user"]) => {
    act(() => screen.getByRole("gridcell", { name: from }).focus());
    await user.keyboard(`{Shift>}${"{ArrowDown}".repeat(Number(to) - 1)}{/Shift}`);
  };

  it("go together when one of them is dragged, as one change that one undo takes back", async () => {
    const { user, api, server } = await open();
    await mark("Row 1", "2", user);
    const second = await handle("Row 2");
    await user.pointer({ target: second, keys: "[MouseLeft>]" });
    const held = drag(second);
    held?.over(await lineOf("Row 4"), { part: 0 });
    expect(document.querySelectorAll("[data-dragged]")).toHaveLength(2);
    held?.drop();
    expect(await names()).toEqual(["Row 3", "Row 1", "Row 2", "Row 4"]);
    await waitFor(() => expect(server.titles()).toEqual(["Row 3", "Row 1", "Row 2", "Row 4"]));
    expect(api.calls(TOGETHER).map(({ body }) => body)).toMatchObject([
      { page_ids: [id(1), id(2)], after_page_id: id(3) },
    ]);
    expect(api.calls(MOVE)).toHaveLength(0);
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]));
    expect(api.calls(TOGETHER)).toHaveLength(2);
    expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]);
  });

  it("are not said to be back when nobody knows any more where they stood", async () => {
    const { user, api } = await open({}, { [TOGETHER]: () => apiFailure("already_done") });
    await mark("Row 1", "2", user);
    const second = await handle("Row 2");
    await user.pointer({ target: second, keys: "[MouseLeft>]" });
    const held = drag(second);
    held?.over(await lineOf("Row 4"), { part: 0 });
    held?.drop();
    await waitFor(() => expect(api.calls(TOGETHER)).toHaveLength(1));
    await user.keyboard("{Control>}z{/Control}");
    expect((await screen.findAllByText("There is nothing to undo.")).length).toBeGreaterThan(0);
    expect(screen.queryByText(/the place of 2 rows/u)).not.toBeInTheDocument();
  });

  it("stay when another row is dragged, and are back when the server refuses", async () => {
    const { user, api } = await open(
      {},
      { [TOGETHER]: () => apiFailure("forbidden", { message: "you may not" }) },
    );
    await mark("Row 1", "2", user);
    const fourth = await handle("Row 4");
    await user.pointer({ target: fourth, keys: "[MouseLeft>]" });
    const alone = drag(fourth);
    alone?.over(await lineOf("Row 1"), { part: 0 });
    alone?.drop();
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect(await names()).toEqual(["Row 4", "Row 1", "Row 2", "Row 3"]);
    await user.pointer({ target: fourth, keys: "[/MouseLeft]" });
    await user.keyboard("{Escape}");
    await mark("Row 1", "2", user);
    const first = await handle("Row 1");
    await user.pointer({ target: first, keys: "[MouseLeft>]" });
    const held = drag(first);
    held?.over(await lineOf("Row 3"), { part: 1 });
    held?.drop();
    expect((await screen.findAllByText("2 rows were not moved")).length).toBeGreaterThan(0);
    await waitFor(async () => expect(await names()).toEqual(["Row 4", "Row 1", "Row 2", "Row 3"]));
  });
});

it("is in one group only when it goes on before the server has answered", async () => {
  const turn = deferred();
  const app = await open(
    { views: [grouped] },
    {
      [MOVE]: async (call) => {
        await turn.promise;
        return app.server.handlers[MOVE]?.(call) ?? apiFailure("internal");
      },
    },
  );
  const held = drag(await handle("Row 1"));
  held?.over(await lineOf("Row 3"), { part: 1 });
  held?.drop();
  const again = drag(await handle("Row 1"));
  again?.over(await lineOf("Row 4"), { part: 1 });
  again?.drop();
  expect(await names()).toEqual(["Row 2", "Row 3", "Row 4", "Row 1"]);
  turn.resolve();
  await waitFor(() => expect(app.api.calls(MOVE)).toHaveLength(2));
  // It is in the place that the server has for it once somebody goes elsewhere.
  act(() => screen.getByRole("gridcell", { name: "Row 2" }).focus());
  await waitFor(async () => expect(await names()).toEqual(["Row 2", "Row 3", "Row 4", "Row 1"]));
});

describe("a row that is dragged where something sorts the rows", () => {
  it("stays, and why is said, with the way to an order by hand", async () => {
    const { user, api } = await open({ views: [aView(1, { sorts: [...byPoints] })] });
    expect(await names()).toEqual(["Row 4", "Row 3", "Row 2", "Row 1"]);
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("Row 4"), { part: 0 });
    held?.drop();
    expect((await screen.findAllByText("The rows are sorted by Points")).length).toBeGreaterThan(0);
    expect(api.calls(MOVE)).toHaveLength(0);
    const [button] = await screen.findAllByRole("button", { name: "Remove the sorting" });
    await user.click(button ?? document.body);
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]));
    expect(screen.getByText("Only you see the rows like this.")).toBeInTheDocument();
  });

  it("goes into another group all the same, to its place by the sorting", async () => {
    const view = { ...grouped, sorts: [...byPoints] };
    const { api } = await open({ views: [view] });
    const held = drag(await handle("Row 1"));
    held?.over(await lineOf("Row 3"), { part: 1 });
    expect(marked()).toEqual([["Done2", "into"]]);
    held?.drop();
    await waitFor(() => expect(api.calls(MOVE)).toHaveLength(1));
    expect(api.calls(MOVE)[0]?.body).toEqual({
      values: { [status.id]: done.id },
      expected: { [status.id]: todo.id },
    });
  });
});

describe("the menu of a row", () => {
  const choose = async (user: Awaited<ReturnType<typeof open>>["user"], name: string) => {
    await user.click(await screen.findByRole("button", { name: "Actions for Row 2" }));
    await user.click(await screen.findByRole("menuitem", { name }));
  };

  it("sends it to either end", async () => {
    const { user, server } = await open();
    await choose(user, "Move to the bottom");
    await waitFor(() => expect(server.titles()).toEqual(["Row 1", "Row 3", "Row 4", "Row 2"]));
    await choose(user, "Move to the top");
    await waitFor(() => expect(server.titles()).toEqual(["Row 2", "Row 1", "Row 3", "Row 4"]));
    expect(await names()).toEqual(["Row 2", "Row 1", "Row 3", "Row 4"]);
  });

  it("puts it in another group", async () => {
    const { user, server } = await open({ views: [grouped] });
    await user.click(await screen.findByRole("button", { name: "Actions for Row 2" }));
    const groups = await screen.findByRole("menuitem", { name: "Move to group" });
    act(() => groups.focus());
    await user.keyboard("{ArrowRight}");
    expect(screen.queryByRole("menuitem", { name: "To do" })).toBeNull();
    const into = await screen.findByRole("menuitem", { name: "Done" });
    act(() => into.focus());
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(valueIn(server.row(id(2)).values, status.id)).toEqual(inOption(done)),
    );
    expect(await names()).toEqual(["Row 1", "Row 3", "Row 4", "Row 2"]);
  });

  it("says why it has no place where something sorts the rows, as the keys do", async () => {
    const { user } = await open({ views: [aView(1, { sorts: [...byPoints] })] });
    act(() => screen.getByRole("gridcell", { name: "Row 2" }).focus());
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect((await screen.findAllByText("The rows are sorted by Points")).length).toBeGreaterThan(0);
    await user.click(await screen.findByRole("button", { name: "Actions for Row 2" }));
    expect(await screen.findByText(/^Sorted by Points/)).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Move up" })).toBeNull();
    await user.click(screen.getByRole("menuitem", { name: "Remove the sorting" }));
    // The row that somebody is in stays until they leave it.
    await user.click(screen.getByRole("textbox", { name: "Title" }));
    await waitFor(async () => expect(await names()).toEqual(["Row 1", "Row 2", "Row 3", "Row 4"]));
  });
});

describe("a row that is not stored yet", () => {
  it("stays where it is and says why, and nothing says that it has moved", async () => {
    const made = deferred();
    const answer: { from: MockHandlers } = { from: {} };
    const ROWS = `POST ${W}/databases/{page_id}/rows` as const;
    const app = await open(
      {},
      {
        [ROWS]: async (call) => {
          await made.promise;
          return answer.from[ROWS]?.(call) ?? apiFailure("internal");
        },
      },
    );
    answer.from = app.server.handlers;
    await app.user.click(await screen.findByRole("gridcell", { name: "New row: type its name" }));
    await app.user.keyboard("Seeds{Enter}");
    await waitFor(async () => expect(await names()).toContain("Seeds"));
    const held = drag(await handle("Seeds"));
    held?.over(await lineOf("Row 1"), { part: 0 });
    held?.drop();
    expect((await screen.findAllByText("“Seeds” is not stored yet")).length).toBeGreaterThan(0);
    // Nor do others go that are marked together with it.
    const seeds = await handle("Seeds");
    act(() => seeds.focus());
    await app.user.keyboard("{Shift>}{ArrowUp}{/Shift}");
    await app.user.pointer({ target: seeds, keys: "[MouseLeft>]" });
    const both = drag(seeds);
    both?.over(await lineOf("Row 1"), { part: 0 });
    expect(document.querySelectorAll("[data-dragged]")).toHaveLength(2);
    both?.drop();
    expect(app.api.calls(`POST ${W}/pages/move`)).toHaveLength(0);
    expect((await names()).at(0)).toBe("Row 1");
    expect(screen.queryByText(/^Seeds is /)).toBeNull();
    expect(app.api.calls(MOVE)).toHaveLength(0);
    made.resolve();
    await waitFor(() => expect(app.server.titles()).toContain("Seeds"));
  });
});
