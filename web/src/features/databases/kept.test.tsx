import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { Property } from "@/api/types";
import { valueIn } from "@/api/values";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { cellOf, cells, openTasks, reload } from "./testing/open";
import {
  aDatabase,
  amount,
  aRow,
  aView,
  doing,
  due,
  inOption,
  notes,
  points,
  status,
  todo,
} from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;
const MAKE = `POST ${W}/databases/{page_id}/rows` as const;
const SEARCH = `POST ${W}/databases/{page_id}/search` as const;
const unsaved = () => screen.findByRole("list", { name: "Values that are not saved" });

const few = (...columns: Property[]) => ({ columns });
const row = (n: number) => aRow(n).id;
const one = () => [aRow(1, { [points.id]: amount(3) })];

/** Writes in a cell of the row, as somebody does. */
async function write(user: Awaited<ReturnType<typeof openTasks>>["user"], text: string) {
  await user.click(await cellOf("Row 1", 1));
  await user.clear(screen.getByRole("textbox", { name: "Points of Row 1" }));
  await user.keyboard(text);
}

describe("a value of a row that was not stored", () => {
  it("is there after a reload whichever of the page's two lists comes first", async () => {
    const away = { more: { [VALUES]: () => apiFailure("internal") } };
    const { user, unmount } = await openTasks(one(), few(points), away);
    await write(user, "5{Enter}");
    await unsaved();
    unmount();
    await reload();
    // The properties of the database are there long before its rows.
    await openTasks(one(), few(points), {
      more: {
        [`GET ${W}/pages/{page_id}/properties`]: () => ({ items: [], next: null }),
        [`GET ${W}/databases/{page_id}`]: async () => {
          await new Promise((resolve) => window.requestAnimationFrame(resolve));
          return aDatabase({ columns: [points] });
        },
      },
    });
    expect(await unsaved()).toHaveTextContent("“5”");
  });

  it("is still there after a second one, when nobody has decided", async () => {
    const first = await openTasks(one(), few(points));
    await write(first.user, "42");
    first.unmount();
    for (let n = 0; n < 3; n += 1) {
      await reload();
      const again = await openTasks(one(), few(points));
      expect(await unsaved()).toHaveTextContent(
        "“42” was typed in Points of Row 1 and not saved before its field was closed.",
      );
      again.unmount();
    }
  });

  it("goes on while somebody looks at another view, and is there when they come back", async () => {
    const sending = deferred();
    const { user, server } = await openTasks(
      one(),
      { ...few(points), views: [aView(1), aView(2, { name: "Second" })] },
      {
        more: {
          [VALUES]: async () => {
            await sending.promise;
            return apiFailure("forbidden", { message: "you may not" });
          },
        },
      },
    );
    await write(user, "5{Enter}");
    await user.click(screen.getByRole("tab", { name: "Second" }));
    sending.resolve();
    expect(await unsaved()).toHaveTextContent("“5” was not saved in Points of Row 1. You may not");
    expect(valueIn(server.row(row(1)).values, points.id)).toEqual(amount(3));
  });
});

describe("a value of a row that the view does not show", () => {
  it("is said with the name of its row", async () => {
    const away = { more: { [VALUES]: () => apiFailure("internal") } };
    const { user, unmount } = await openTasks(one(), few(points), away);
    await write(user, "5{Enter}");
    await unsaved();
    unmount();
    await reload();
    const none = aView(1, { filters: [{ property: points.id, is: "above", value: 100 }] });
    await openTasks(one(), { ...few(points), views: [none] });
    expect(await unsaved()).toHaveTextContent("“5” was saved in Points of Row 1");
  });
});

describe("a row that was not made", () => {
  it("comes back with what it had beside its name, and is made with it", async () => {
    const view = aView(1, { filters: [{ property: status.id, is: "any_of", value: [doing.id] }] });
    const setup = { ...few(status, notes), views: [view] };
    const away = { more: { [MAKE]: () => apiFailure("internal") } };
    const { user, unmount } = await openTasks([], setup, away);
    await user.click(await screen.findByRole("gridcell", { name: "New row: type its name" }));
    await user.keyboard("Order seeds{Enter}");
    await unsaved();
    unmount();
    await reload();
    const { server, user: later } = await openTasks([], setup);
    const list = await unsaved();
    expect(list).toHaveTextContent("“Order seeds”");
    await later.click(within(list).getByRole("button", { name: /^Save (?:it|again)$/ }));
    await waitFor(() => expect(server.titles()).toEqual(["Order seeds"]));
    const [made] = server.search({}).items;
    expect(valueIn(made?.values ?? [], status.id)).toEqual(inOption(doing));
  });

  it("keeps its name from the first letter on", async () => {
    const { user, unmount } = await openTasks([], few(status));
    await user.click(await screen.findByText("Type a name to make the first row"));
    await user.keyboard("Order se");
    unmount();
    await reload();
    await openTasks([], few(status));
    expect(await unsaved()).toHaveTextContent("“Order se”");
  });
});

describe("a tab that is open over midnight", () => {
  it("asks again for what is due today", async () => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 10, 12) });
    const today = aView(1, { filters: [{ property: due.id, is: "exactly", value: "today" }] });
    const { api } = await openTasks(one(), { ...few(due), views: [today] });
    await waitFor(() => expect(api.calls(SEARCH)).not.toHaveLength(0));
    expect(api.calls(SEARCH).at(-1)?.body).toMatchObject({ today: "2026-12-10" });
    vi.setSystemTime(new Date(2026, 11, 11, 8));
    act(() => void document.dispatchEvent(new Event("visibilitychange")));
    await waitFor(() =>
      expect(api.calls(SEARCH).at(-1)?.body).toMatchObject({ today: "2026-12-11" }),
    );
  });
});

describe("a choice of one option", () => {
  it("is taken back by one undo, also right after it was made", async () => {
    const { user, server } = await openTasks(
      [aRow(1, { [status.id]: inOption(todo) })],
      few(status),
    );
    await user.click(await cellOf("Row 1", 1));
    await user.keyboard("doing{Enter}");
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(() =>
      expect(valueIn(server.row(row(1)).values, status.id)).toEqual(inOption(todo)),
    );
    expect(await cells()).toContainEqual(["Row 1", "To do"]);
  });
});
