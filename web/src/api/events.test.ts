import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { runErasers } from "../lib/erasers";
import { testId } from "../test/ids";
import { mockSockets, type MockSocket } from "../test/socket-mock";
import { openWorkspaceEvents, type EventHandlers } from "./events";
import { resumeWorkspaceEvents } from "./events-resume";

const workspace = testId("WorkspaceId", 1);
const page = testId("PageId", 2);

function handlers() {
  return {
    ready: vi.fn(),
    resync: vi.fn(),
    pages_changed: vi.fn(),
    pages_removed: vi.fn(),
    tree_changed: vi.fn(),
    access_changed: vi.fn(),
    spaces_changed: vi.fn(),
    members_changed: vi.fn(),
    workspace_changed: vi.fn(),
    favorites_changed: vi.fn(),
    inbox_changed: vi.fn(),
    tags_changed: vi.fn(),
    values_changed: vi.fn(),
    properties_changed: vi.fn(),
    closed: vi.fn(),
  } satisfies EventHandlers;
}

let sockets: MockSocket[];
let on: ReturnType<typeof handlers>;

const last = () => {
  const socket = sockets.at(-1);
  if (socket === undefined) throw new Error("no socket was opened");
  return socket;
};

function answer(response: () => Response | Promise<Response>) {
  const fetchMock = vi.fn(() => Promise.resolve(response()));
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

beforeEach(() => {
  vi.useFakeTimers();
  // In the middle, where the random factor is exactly 1.
  vi.spyOn(Math, "random").mockReturnValue(0.5);
  sockets = mockSockets();
  on = handlers();
});

afterEach(async () => {
  // Closes what a test left open, or waiting for a sign-in.
  await runErasers();
  vi.useRealTimers();
});

describe("openWorkspaceEvents", () => {
  it("connects to the workspace's socket on this page's own server", () => {
    openWorkspaceEvents(workspace, on);
    const { host } = window.location;
    expect(last().url).toBe(`ws://${host}/api/workspaces/${workspace}/events`);
  });

  it("hands each event to its own handler", () => {
    openWorkspaceEvents(workspace, on);
    last().accept();

    last().deliver({ type: "ready" });
    last().deliver({ type: "pages_changed", page_ids: [page] });

    expect(on.ready).toHaveBeenCalledExactlyOnceWith({ type: "ready" });
    expect(on.pages_changed).toHaveBeenCalledExactlyOnceWith({
      type: "pages_changed",
      page_ids: [page],
    });
    expect(on.resync).not.toHaveBeenCalled();
  });

  it.each([
    "not json",
    "null",
    `{"type":"brand_new"}`,
    `{"type":"toString"}`,
    `{"type":"pages_changed"}`,
    `{"type":"pages_changed","page_ids":["../x"]}`,
    `{"type":"properties_changed","database_ids":["../x"]}`,
    `{"type":"properties_changed","database_ids":"all"}`,
  ])("takes a frame it cannot read as a missed change: %s", (frame) => {
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().deliver(frame);
    expect(on.resync).toHaveBeenCalledExactlyOnceWith({ type: "resync" });
  });

  it.each([
    [4401, "signed_out"],
    [4403, "removed"],
    [4404, "deleted"],
  ] as const)("ends for good on %i", (code, why) => {
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(code);
    vi.advanceTimersByTime(600_000);
    expect(on.closed).toHaveBeenCalledExactlyOnceWith(why);
    expect(sockets).toHaveLength(1);
  });

  it.each([1001, 1006, 1011, 1013])("comes back after a %i", (code) => {
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(code);
    vi.advanceTimersByTime(1000);
    expect(sockets).toHaveLength(2);
    expect(on.closed).not.toHaveBeenCalled();
  });

  it("waits 1, 2, 4, 8, 16 and then always 30 seconds", () => {
    openWorkspaceEvents(workspace, on);
    for (const seconds of [1, 2, 4, 8, 16, 30, 30]) {
      const before = sockets.length;
      last().accept();
      last().drop(1011);
      vi.advanceTimersByTime(seconds * 1000 - 1);
      expect(sockets).toHaveLength(before);
      vi.advanceTimersByTime(1);
      expect(sockets).toHaveLength(before + 1);
    }
  });

  it.each([
    [0, 500],
    [0.999, 1499],
  ])("spreads the wait: a random number of %d gives %d ms", (random, wait) => {
    vi.mocked(Math.random).mockReturnValue(random);
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(1011);
    vi.advanceTimersByTime(wait - 1);
    expect(sockets).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(sockets).toHaveLength(2);
  });

  it("starts at one second again once a connection held for a minute", () => {
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(1011);
    vi.advanceTimersByTime(1000);

    last().accept();
    vi.advanceTimersByTime(60_000);
    last().drop(1011);
    vi.advanceTimersByTime(1000);

    expect(sockets).toHaveLength(3);
  });

  it("does nothing more after close(), connected or waiting", () => {
    const connected = openWorkspaceEvents(workspace, on);
    const first = last();
    first.accept();
    connected.close();
    first.deliver({ type: "ready" });
    first.drop(1000);

    const waiting = openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(1011);
    waiting.close();
    vi.advanceTimersByTime(600_000);

    expect(first.closedWith).toBe(1000);
    expect(sockets).toHaveLength(2);
    expect(on.ready).not.toHaveBeenCalled();
    expect(on.closed).not.toHaveBeenCalled();
  });
});

describe("a wait that has become pointless", () => {
  function waiting() {
    const events = openWorkspaceEvents(workspace, on);
    for (const seconds of [1, 2, 4, 8, 16]) {
      last().accept();
      last().drop(1011);
      vi.advanceTimersByTime(seconds * 1000);
    }
    last().accept();
    last().drop(1011);
    expect(sockets).toHaveLength(6);
    return events;
  }
  const show = (state: DocumentVisibilityState) => {
    vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
    document.dispatchEvent(new Event("visibilitychange"));
  };

  it("ends when the network is back", () => {
    waiting();
    window.dispatchEvent(new Event("online"));
    expect(sockets).toHaveLength(7);
    vi.advanceTimersByTime(60_000);
    expect(sockets).toHaveLength(7);
  });

  it("ends when the network is back in a tab nobody looks at", () => {
    waiting();
    show("hidden");
    window.dispatchEvent(new Event("online"));
    expect(sockets).toHaveLength(7);
  });

  it("ends when someone looks at the tab again, not when they turn away", () => {
    waiting();
    show("hidden");
    expect(sockets).toHaveLength(6);
    show("visible");
    expect(sockets).toHaveLength(7);
  });

  it("changes nothing while connected or after close()", () => {
    const events = openWorkspaceEvents(workspace, on);
    last().accept();
    window.dispatchEvent(new Event("online"));
    show("visible");
    expect(sockets).toHaveLength(1);
    last().drop(1011);
    events.close();
    window.dispatchEvent(new Event("online"));
    show("visible");
    expect(sockets).toHaveLength(1);
  });
});

describe("signing in again", () => {
  const refuse = () =>
    answer(() =>
      Response.json({ code: "unauthenticated", message: "no", field: null }, { status: 401 }),
    );

  it("opens the socket that the end of the session had closed", () => {
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(4401);
    resumeWorkspaceEvents();
    expect(sockets).toHaveLength(2);
    last().accept();
    last().deliver({ type: "ready" });
    expect(on.ready).toHaveBeenCalledOnce();
    resumeWorkspaceEvents();
    expect(sockets).toHaveLength(2);
  });

  it("opens one that was refused", async () => {
    refuse();
    openWorkspaceEvents(workspace, on);
    last().drop(1006);
    await vi.advanceTimersByTimeAsync(0);
    expect(on.closed).toHaveBeenCalledWith("signed_out");
    resumeWorkspaceEvents();
    expect(sockets).toHaveLength(2);
  });

  it("counts for a socket of the old session that ends only afterwards, once", async () => {
    refuse();
    openWorkspaceEvents(workspace, on);
    last().accept();
    resumeWorkspaceEvents();
    expect(sockets).toHaveLength(1);
    last().drop(4401);
    await vi.advanceTimersByTimeAsync(0);
    expect(sockets).toHaveLength(2);
    expect(on.closed).not.toHaveBeenCalled();

    last().drop(1006);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(sockets).toHaveLength(2);
    expect(on.closed).toHaveBeenCalledExactlyOnceWith("signed_out");
  });

  it.each([4403, 4404])("changes nothing after a %i or a close()", (code) => {
    openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(code);
    const closed = openWorkspaceEvents(workspace, on);
    last().accept();
    last().drop(4401);
    closed.close();
    resumeWorkspaceEvents();
    expect(sockets).toHaveLength(2);
  });
});

it("ends when this browser's copy of the data is erased", async () => {
  openWorkspaceEvents(workspace, on);
  const socket = last();
  socket.accept();
  await runErasers();
  expect(socket.closedWith).toBe(1000);
  socket.deliver({ type: "ready" });
  expect(on.ready).not.toHaveBeenCalled();
});

describe("a connection that is refused", () => {
  // The browser does not say why: it reports 1006 for a 401, a 404 and a server that is down.
  it.each([
    [401, "unauthenticated", "signed_out"],
    [404, "not_found", "removed"],
  ])("asks the workspace, and ends for good on %i", async (status, code, why) => {
    const fetchMock = answer(() => Response.json({ code, message: "no", field: null }, { status }));
    openWorkspaceEvents(workspace, on);
    last().drop(1006);
    await vi.advanceTimersByTimeAsync(600_000);

    expect(fetchMock).toHaveBeenCalledExactlyOnceWith(
      `/api/workspaces/${workspace}`,
      expect.anything(),
    );
    expect(on.closed).toHaveBeenCalledExactlyOnceWith(why);
    expect(sockets).toHaveLength(1);
  });

  it("comes back later when the server is down or the workspace is still there", async () => {
    answer(() => Promise.reject(new TypeError("Failed to fetch")));
    openWorkspaceEvents(workspace, on);
    last().drop(1006);
    await vi.advanceTimersByTimeAsync(1000);
    expect(sockets).toHaveLength(2);

    answer(() => Response.json({}));
    last().drop(1006);
    await vi.advanceTimersByTimeAsync(2000);
    expect(sockets).toHaveLength(3);
    expect(on.closed).not.toHaveBeenCalled();
  });

  it("stays closed when it is closed while asking", async () => {
    answer(() =>
      Response.json({ code: "unauthenticated", message: "no", field: null }, { status: 401 }),
    );
    const events = openWorkspaceEvents(workspace, on);
    last().drop(1006);
    events.close();
    await vi.advanceTimersByTimeAsync(600_000);
    expect(on.closed).not.toHaveBeenCalled();
    expect(sockets).toHaveLength(1);
  });
});
