import { act, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";

import type { MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { names, openTasks, reload } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import { status } from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const MAKE = `POST ${W}/databases/{page_id}/rows` as const;
const SEARCH = `POST ${W}/databases/{page_id}/search` as const;

/** Whether the browser would ask before the tab goes. */
function isAsked(): boolean {
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return leaving.defaultPrevented;
}

/** What has happened to the request that makes the row when the tab goes. */
type Moment =
  /** The name stands in its field. */
  | "it is typed"
  /** Enter was pressed, and nothing has been sent. */
  | "it is entered"
  /** The request is on its way, and the server makes the row later, or never. */
  | "it is sent, and arrives later"
  | "it is sent, and gets lost"
  /** The server has the row, and the answer is on its way. */
  | "it is made"
  /** The answer is there, and the list of the rows is being read anew. */
  | "it is answered";

it.each<Moment>([
  "it is typed",
  "it is entered",
  "it is sent, and arrives later",
  "it is sent, and gets lost",
  "it is made",
  "it is answered",
])("a new row is there or offered after a reload in the moment in which %s", async (moment) => {
  const arrives = deferred();
  const answers = deferred();
  let server: DatabaseServer | null = null;
  const isLate = moment.startsWith("it is sent");
  const more: MockHandlers = {
    [MAKE]: async (call) => {
      if (isLate) await arrives.promise;
      const answer = await server?.handlers[MAKE]?.(call);
      if (answer === undefined) throw new Error("no answer");
      if (moment !== "it is answered") await answers.promise;
      return answer;
    },
  };
  const first = await openTasks([], { columns: [status] }, { more });
  ({ server } = first);
  const { user, api } = first;
  await user.click(await screen.findByText("Type a name to make the first row"));
  await user.keyboard("Order seeds");
  const held = deferred();
  if (moment === "it is answered") first.server.hold = held.promise;
  if (moment !== "it is typed") await user.keyboard("{Enter}");
  if (moment === "it is made") await waitFor(() => expect(first.server.titles()).toHaveLength(1));
  if (isLate) await waitFor(() => expect(api.calls(MAKE)).toHaveLength(1));
  if (moment === "it is answered") {
    await waitFor(() => expect(api.calls(SEARCH).length).toBeGreaterThan(1));
  }
  const isStored = first.server.titles().includes("Order seeds");
  const isHeld = isAsked();
  first.unmount();
  await reload();

  const again = await openTasks([], { columns: [status] });
  for (const [id, row] of first.server.rows) again.server.rows.set(id, row);
  act(() => again.say({ type: "ready" }));
  const offers = () =>
    screen.queryByRole("list", { name: "Values that are not saved" })?.textContent ?? "";
  if (moment === "it is answered") {
    await waitFor(async () => expect(await names()).toEqual(["Order seeds"]));
    expect(offers()).toBe("");
    return;
  }
  // Nobody has said that it is stored, so the browser asks, and whoever goes all the same finds the name again.
  expect(isHeld).toBe(true);
  await waitFor(() => expect(offers()).toContain("Order seeds"));
  expect(await names()).toEqual(isStored ? ["Order seeds"] : []);
});
