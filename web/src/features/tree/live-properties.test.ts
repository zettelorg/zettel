import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { mockSockets, type MockSocket } from "@/test/socket-mock";

import { createLive } from "./live";
import { aNode, aPart, aSpace, settled } from "./testing";

const workspace = testId("WorkspaceId", 1);
const page = (n: number) => testId("PageId", n);
const W = "/api/workspaces/{workspace_id}";

let sockets: MockSocket[];
let client: QueryClient;
let stop: () => void;

async function say(event: object) {
  sockets.at(-1)?.deliver(event);
  await vi.advanceTimersByTimeAsync(0);
  await settled();
}

/** What is kept about properties: of the workspace, of pages 1 and 2, and of the databases 1 and 2. */
const kept = {
  properties: keys.properties(workspace),
  on1: keys.pageProperties(workspace, page(1)),
  on2: keys.pageProperties(workspace, page(2)),
  database1: keys.database(workspace, page(1)),
  rows1: [...keys.rows(workspace, page(1)), "first"],
  database2: keys.database(workspace, page(2)),
  rows2: [...keys.rows(workspace, page(2)), "first"],
};
const all = [
  "properties",
  "on1",
  "on2",
  "database1",
  "rows1",
  "database2",
  "rows2",
] as const satisfies readonly (keyof typeof kept)[];

const stale = () => all.filter((name) => client.getQueryState(kept[name])?.isInvalidated === true);
const held = () => all.filter((name) => client.getQueryData(kept[name]) !== undefined);

beforeEach(async () => {
  vi.useFakeTimers();
  sockets = mockSockets();
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  mockApi({
    [`GET ${W}/tree`]: () =>
      aPart([aNode(1, { kind: "database" }), aNode(2, { kind: "database" })]),
    [`GET ${W}/spaces`]: () => listOf([aSpace(1)]),
    [`GET ${W}/favorites`]: () => listOf([]),
    [`GET ${W}/recent`]: () => listOf([]),
    [`GET ${W}/pages`]: () => listOf([aNode(1, { kind: "database" })]),
  });
  stop = createLive(client, workspace).connect(() => undefined);
  sockets.at(-1)?.accept();
  await say({ type: "ready" });
  for (const name of all) client.setQueryData(kept[name], name);
});

afterEach(() => {
  stop();
  client.clear();
  vi.useRealTimers();
});

describe("what is kept about properties, live", () => {
  it("asks for the values of the pages that an event names, and for the rows of every database", async () => {
    await say({ type: "values_changed", page_ids: [page(1)] });
    expect(stale()).toEqual(["on1", "database1", "rows1", "database2", "rows2"]);
  });

  it("asks for the databases that show a property that is another one", async () => {
    await say({ type: "properties_changed", database_ids: [page(2)] });
    expect(stale()).toEqual(["properties", "on1", "on2", "database2", "rows2"]);
  });

  it("asks for everything when it can be any property", async () => {
    await say({ type: "properties_changed", database_ids: null });
    expect(stale()).toEqual(all);
  });

  // The server counts on this: with a change of access it does not say that many values changed as well.
  it("asks for everything when access changed", async () => {
    await say({ type: "access_changed" });
    expect(stale()).toEqual(all);
  });

  // A row is a page that the tree does not hold: the event about it is all that says so.
  it("asks for the rows again when a page changed, which may be a row", async () => {
    await say({ type: "pages_changed", page_ids: [page(7)] });
    expect(stale()).toEqual(["database1", "rows1", "database2", "rows2"]);
  });

  it("asks for the rows again when much of the tree changed", async () => {
    await say({ type: "tree_changed" });
    expect(stale()).toEqual(expect.arrayContaining(["rows1", "rows2"]));
  });

  it("forgets a database with its page, and asks the others for their rows", async () => {
    await say({ type: "pages_removed", page_ids: [page(2)] });
    expect(held()).toEqual(["properties", "on1", "database1", "rows1"]);
    expect(stale()).toEqual(["database1", "rows1"]);
  });
});
