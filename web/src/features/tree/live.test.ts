import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { assistantSettingsKeys } from "@/api/assistant-settings-keys";
import { keys } from "@/api/keys";
import type { RecentPage, TreePage } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { mockSockets, type MockSocket } from "@/test/socket-mock";

import type { SocketEnd } from "./events";
import { createLive, type Live } from "./live";
import { PATIENCE } from "@/lib/patience";
import { inSpace, aNode, aPart, aSpace, settled } from "./testing";

const workspace = testId("WorkspaceId", 1);
const page = (n: number) => testId("PageId", n);
const W = "/api/workspaces/{workspace_id}";

const visit = (n: number): RecentPage => ({
  page_id: page(n),
  visited_at: testTime("2026-12-24T10:00:00Z"),
  score_milli: 1000,
});

let sockets: MockSocket[];
let client: QueryClient;
let live: Live;
let ended: ReturnType<typeof vi.fn<(why: SocketEnd) => void>>;
let stop: () => void;

/** The server with these pages in the tree, and whatever else a test says. */
function server(tree: () => TreePage | Promise<TreePage>, more: MockHandlers = {}) {
  return mockApi({
    [`GET ${W}/tree`]: tree,
    [`GET ${W}/spaces`]: () => listOf([aSpace(1)]),
    [`GET ${W}/favorites`]: () => listOf([]),
    [`GET ${W}/recent`]: () => listOf([visit(1), visit(2)]),
    ...more,
  });
}

const last = () => {
  const socket = sockets.at(-1);
  if (socket === undefined) throw new Error("no socket was opened");
  return socket;
};

async function say(event: object) {
  last().deliver(event);
  await vi.advanceTimersByTimeAsync(0);
  await settled();
}

const titles = () =>
  live.store
    .view()
    .tree.childrenOf(inSpace(1))
    .map(({ title }) => title);

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(0.5);
  sockets = mockSockets();
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  live = createLive(client, workspace);
  ended = vi.fn<(why: SocketEnd) => void>();
  stop = live.connect(ended);
  last().accept();
});

afterEach(() => {
  stop();
  client.clear();
  vi.useRealTimers();
});

describe("the pages of a workspace, live", () => {
  it("asks for nothing before the socket says it is ready", async () => {
    const api = server(() => aPart([aNode(1)]));
    await settled();
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(0);
    expect(live.store.view().loaded).toBe(false);
  });

  it("then asks for the tree, the spaces, the favourites and the recent pages at the same time", async () => {
    let answerTree: (part: TreePage) => void = () => undefined;
    const api = server(() => new Promise<TreePage>((resolve) => (answerTree = resolve)));
    await say({ type: "ready" });
    for (const route of ["tree", "spaces", "favorites", "recent"] as const) {
      expect(api.calls(`GET ${W}/${route}`), route).toHaveLength(1);
    }
    answerTree(aPart([aNode(1)]));
    await settled();
    expect(titles()).toEqual(["Page 1"]);
    expect(client.getQueryData(keys.recent(workspace))).toEqual([visit(1), visit(2)]);
    // The spaces are shown with the tree, and are in the cache for every other screen.
    expect(live.store.view().spaces).toEqual([aSpace(1)]);
    expect(client.getQueryData(keys.spaces(workspace))).toEqual([aSpace(1)]);
  });

  it("asks for the parts of the tree one after the other, each after the last page of the one before", async () => {
    const api = server(() => aPart([aNode(1)]));
    api.mock({
      [`GET ${W}/tree`]: ({ query }) =>
        query["after"] === undefined ? aPart([aNode(1), aNode(2)], aNode(2)) : aPart([aNode(3)]),
    });
    await say({ type: "ready" });
    expect(api.calls(`GET ${W}/tree`).map(({ query }) => query)).toEqual([{}, { after: page(2) }]);
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
  });

  it("marks everything of the workspace as out of date on ready and on resync", async () => {
    server(() => aPart([]));
    client.setQueryData(keys.members(workspace), []);
    client.setQueryData(keys.session, signedIn());
    await say({ type: "ready" });
    expect(client.getQueryState(keys.members(workspace))?.isInvalidated).toBe(true);
    expect(client.getQueryState(keys.session)?.isInvalidated).toBe(false);

    client.setQueryData(keys.groups(workspace), []);
    await say({ type: "resync" });
    expect(client.getQueryState(keys.groups(workspace))?.isInvalidated).toBe(true);
    // The role may be among what was missed. The first time the page had only just asked.
    expect(client.getQueryState(keys.session)?.isInvalidated).toBe(true);
  });

  it("asks for the pages that changed, and marks their open pages as out of date", async () => {
    const api = server(() => aPart([aNode(1), aNode(2)]), {
      [`GET ${W}/pages`]: () => listOf([aNode(2, { title: "Renamed" })]),
    });
    await say({ type: "ready" });
    client.setQueryData(keys.page(workspace, page(2)), "page 2");
    client.setQueryData(keys.page(workspace, page(1)), "page 1");

    await say({ type: "pages_changed", page_ids: [page(2), page(5)] });
    expect(api.calls(`GET ${W}/pages`).map(({ query }) => query)).toEqual([
      { ids: `${page(2)},${page(5)}` },
    ]);
    expect(titles()).toEqual(["Page 1", "Renamed"]);
    expect(client.getQueryState(keys.page(workspace, page(2)))?.isInvalidated).toBe(true);
    expect(client.getQueryState(keys.page(workspace, page(1)))?.isInvalidated).toBe(false);
  });

  it.each([
    { type: "inbox_changed" },
    { type: "pages_changed", page_ids: [page(2)] },
    { type: "pages_removed", page_ids: [page(2)] },
    { type: "tree_changed" },
    { type: "access_changed" },
  ])("marks the inbox as out of date on $type, and nothing of the people", async (event) => {
    server(() => aPart([aNode(1), aNode(2)]), { [`GET ${W}/pages`]: () => listOf([aNode(2)]) });
    await say({ type: "ready" });
    client.setQueryData(keys.inbox(workspace), "what somebody was told");
    client.setQueryData(keys.members(workspace), []);
    await say(event);
    // A notification is shown with its page, and only of a page that its person can open.
    expect(client.getQueryState(keys.inbox(workspace))?.isInvalidated).toBe(true);
    expect(client.getQueryState(keys.members(workspace))?.isInvalidated).toBe(false);
  });

  it("asks for the favourites and the recent pages again when a page appears, once for a burst", async () => {
    const api = server(() => aPart([aNode(1)]), {
      [`GET ${W}/pages`]: () => listOf([aNode(1), aNode(2), aNode(3)]),
    });
    await say({ type: "ready" });
    // Page 1 only changed. Pages 2 and 3 are new here: restored, shared or made.
    await say({ type: "pages_changed", page_ids: [page(1)] });
    await vi.advanceTimersByTimeAsync(1000);
    expect(api.calls(`GET ${W}/favorites`)).toHaveLength(1);

    await say({ type: "pages_changed", page_ids: [page(2)] });
    await say({ type: "pages_changed", page_ids: [page(3)] });
    await vi.advanceTimersByTimeAsync(1000);
    expect(api.calls(`GET ${W}/favorites`)).toHaveLength(2);
    expect(api.calls(`GET ${W}/recent`)).toHaveLength(2);
  });

  it("drops removed pages at once, with what was kept about them", async () => {
    const api = server(() => aPart([aNode(1), aNode(2)]));
    await say({ type: "ready" });
    for (const n of [1, 2]) {
      client.setQueryData(keys.page(workspace, page(n)), "page");
      client.setQueryData(keys.access(workspace, page(n)), "access");
      client.setQueryData(keys.pageInvites(workspace, page(n)), "invites");
    }

    last().deliver({ type: "pages_removed", page_ids: [page(2)] });
    expect(titles()).toEqual(["Page 1"]);
    expect(client.getQueryData(keys.page(workspace, page(2)))).toBeUndefined();
    expect(client.getQueryData(keys.access(workspace, page(2)))).toBeUndefined();
    expect(client.getQueryData(keys.pageInvites(workspace, page(2)))).toBeUndefined();
    expect(client.getQueryData(keys.page(workspace, page(1)))).toBe("page");
    expect(client.getQueryData(keys.recent(workspace))).toEqual([visit(1)]);
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(1);
  });

  it.each(["tree_changed", "access_changed"])(
    "reads the whole tree again on %s, and drops what was kept about pages that are gone",
    async (type) => {
      let pages = [aNode(1), aNode(2)];
      const api = server(() => aPart(pages));
      await say({ type: "ready" });
      client.setQueryData(keys.page(workspace, page(1)), "page");
      client.setQueryData(keys.access(workspace, page(1)), "access");

      pages = [aNode(2), aNode(3)];
      await say({ type });
      expect(api.calls(`GET ${W}/tree`)).toHaveLength(2);
      expect(titles()).toEqual(["Page 2", "Page 3"]);
      expect(client.getQueryData(keys.page(workspace, page(1)))).toBeUndefined();
      expect(client.getQueryData(keys.access(workspace, page(1)))).toBeUndefined();
      expect(client.getQueryData(keys.recent(workspace))).toEqual([visit(2)]);
      // The spaces come with the tree, at the same time. The rest of the workspace is as it was.
      expect(api.calls(`GET ${W}/spaces`)).toHaveLength(2);
      expect(api.calls(`GET ${W}/favorites`)).toHaveLength(1);
    },
  );

  it.each([
    {
      type: "members_changed",
      stale: [keys.members(workspace), keys.groups(workspace)],
      kept: keys.spaces(workspace),
    },
    {
      type: "workspace_changed",
      stale: [
        keys.session,
        keys.assistant(workspace),
        assistantSettingsKeys.ofWorkspace(workspace),
      ],
      kept: keys.members(workspace),
    },
  ])(
    "marks what $type is about as out of date, and nothing else",
    async ({ type, stale, kept }) => {
      server(() => aPart([]));
      await say({ type: "ready" });
      for (const key of [...stale, kept]) client.setQueryData(key, []);
      await say({ type });
      for (const key of stale)
        expect(client.getQueryState(key)?.isInvalidated, String(key)).toBe(true);
      expect(client.getQueryState(kept)?.isInvalidated).toBe(false);
    },
  );

  it.each(["spaces", "favorites"] as const)(
    "asks for the %s again when they changed, whether or not a screen shows them",
    async (what) => {
      const api = server(() => aPart([]));
      await say({ type: "ready" });
      await say({ type: `${what}_changed` });
      expect(api.calls(`GET ${W}/${what}`)).toHaveLength(2);
      expect(api.calls(`GET ${W}/tree`)).toHaveLength(1);
    },
  );

  it("comes back after the session went on under another id, and reads everything again", async () => {
    const api = server(() => aPart([aNode(1)]));
    await say({ type: "ready" });
    last().drop(1012);
    await vi.advanceTimersByTimeAsync(1000);
    expect(sockets).toHaveLength(2);
    expect(ended).not.toHaveBeenCalled();
    last().accept();
    await say({ type: "ready" });
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(2);
  });

  it.each([
    { name: "signed out", code: "unauthenticated", session: true, end: "signed_out" },
    { name: "taken out of the workspace", code: "not_found", session: false, end: "removed" },
  ] as const)(
    "asks the server once when it is refused after a 1012, and stops trying for someone $name",
    async ({ code, session, end }) => {
      // A browser sees no status when a socket is refused, so the workspace is asked for.
      const api = server(() => aPart([]), {
        "GET /api/workspaces/{workspace_id}": () => apiFailure(code),
      });
      client.setQueryData(keys.session, signedIn());
      await say({ type: "ready" });

      last().drop(1012);
      await vi.advanceTimersByTimeAsync(1000);
      expect(sockets).toHaveLength(2);
      // Refused: it closes without ever having opened.
      last().drop(1006);
      await vi.advanceTimersByTimeAsync(10);
      expect(client.getQueryState(keys.session)?.isInvalidated).toBe(session);
      expect(ended.mock.calls).toEqual([[end]]);

      // And no row of upgrades that fail, however long it lasts.
      await vi.advanceTimersByTimeAsync(600_000);
      expect(api.calls("GET /api/workspaces/{workspace_id}")).toHaveLength(1);
      expect(sockets).toHaveLength(2);
    },
  );

  it("says at once that the session has ended, and asks who is signed in", async () => {
    server(() => aPart([]));
    client.setQueryData(keys.session, signedIn());
    last().drop(4401);
    await settled();
    expect(client.getQueryState(keys.session)?.isInvalidated).toBe(true);
    expect(ended).toHaveBeenCalledExactlyOnceWith("signed_out");
  });

  it.each([
    [4403, "removed"],
    [4404, "deleted"],
  ] as const)("says that the workspace is gone for the person on %i", async (code, why) => {
    server(() => aPart([]));
    last().drop(code);
    await settled();
    expect(ended).toHaveBeenCalledExactlyOnceWith(why);
  });

  it("gives a reading up that is not answered in time, and reads again", async () => {
    let answers = false;
    const api = server(() =>
      answers ? aPart([aNode(1)]) : new Promise<TreePage>(() => undefined),
    );
    await say({ type: "ready" });
    await vi.advanceTimersByTimeAsync(PATIENCE - 1);
    expect(live.store.view().failed).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(live.store.view()).toMatchObject({ loaded: false, failed: true });

    answers = true;
    await vi.advanceTimersByTimeAsync(1000);
    await settled();
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(2);
    expect(titles()).toEqual(["Page 1"]);
  });

  it("reads again at once when the socket is ready anew while an answer is still awaited", async () => {
    let answers = false;
    const api = server(() =>
      answers ? aPart([aNode(1)]) : new Promise<TreePage>(() => undefined),
    );
    await say({ type: "ready" });
    answers = true;
    await say({ type: "ready" });
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(2);
    expect(titles()).toEqual(["Page 1"]);
  });

  it("tries again later when the tree cannot be read", async () => {
    let fails = true;
    const api = server(() => {
      if (fails) throw new Error("no network");
      return aPart([aNode(1)]);
    });
    await say({ type: "ready" });
    expect(live.store.view()).toMatchObject({ loaded: false, failed: true });
    fails = false;
    await vi.advanceTimersByTimeAsync(999);
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    await settled();
    expect(titles()).toEqual(["Page 1"]);
  });

  it("saves the tree as the server said it, and shows a saved one until the server answers", async () => {
    server(() => aPart([aNode(1), aNode(2)]));
    await say({ type: "ready" });
    await vi.advanceTimersByTimeAsync(1000);
    expect(client.getQueryData(keys.tree(workspace))).toEqual({
      pages: [aNode(1), aNode(2)],
      complete: true,
    });

    stop();
    const next = createLive(client, workspace);
    stop = next.connect(ended);
    expect(next.store.view().loaded).toBe(true);
    expect(next.store.view().tree.byId.size).toBe(2);
  });

  it("stops listening and asking when it is disconnected", async () => {
    const api = server(() => aPart([aNode(1)]));
    stop();
    expect(last().closedWith).toBe(1000);
    last().deliver({ type: "ready" });
    await settled();
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(0);
  });
});
