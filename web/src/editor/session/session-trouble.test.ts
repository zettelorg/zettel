import { afterEach, describe, expect, it, vi } from "vitest";

import { DOUBT_MS, KEEP_ALIVE_MS } from "./link";
import { UNSAVED_AFTER } from "./save-state";
import { ben, FakeServer } from "./testing/fake-server";
import { openView } from "./testing/view";
import { COLLECT_MS } from "./unsettled";

afterEach(() => vi.useRealTimers());

describe("text that is stored, whose confirmation was lost", () => {
  it("is not sent again, and never said to be unsaved, when the right to edit is gone meanwhile", async () => {
    const server = new FakeServer({ autosave: false });
    const bob = openView(server, { who: ben });
    await server.quiet();
    bob.type(0, 5, " stored");
    await server.quiet();
    // The server stores it, and the connection breaks before it can say so.
    server.last.drop(1006);
    server.save();
    await server.quiet();
    expect(server.text()).toEqual(["first stored", "second"]);
    expect(bob.session.hasUnsent).toBe(true);
    // He may only read by now. The catch-up brings his own entry back.
    for (const socket of server.sockets) socket.level = "view";
    server.setLevel("view", ben);
    bob.session.wake();
    await server.quiet();
    expect(server.last.kinds).toEqual(["join"]);
    expect(bob.session.hasUnsent).toBe(false);
    expect(bob.offers).toEqual([]);
    expect(bob.save()).toEqual({ is: "saved" });
  });

  it("is known to be stored also when the server answers with its whole document", async () => {
    const server = new FakeServer({ autosave: false });
    const bob = openView(server, { who: ben });
    await server.quiet();
    bob.type(0, 5, " stored");
    await server.quiet();
    server.last.drop(1006);
    server.save();
    // The log was tidied away meanwhile: there are no entries to compare with, only clocks.
    server.clean();
    await server.quiet();
    for (const socket of server.sockets) socket.level = "view";
    server.setLevel("view", ben);
    bob.session.wake();
    await server.quiet();
    expect(server.last.kinds).toEqual(["join"]);
    expect(bob.session.hasUnsent).toBe(false);
    expect(bob.offers).toEqual([]);
    expect(bob.save()).toEqual({ is: "saved" });
  });
});

describe("a socket that may be dead without a word", () => {
  /** Ana with a change that the server took and did not confirm, on a clock that the test moves. */
  async function waiting() {
    vi.useFakeTimers();
    const server = new FakeServer({ autosave: false });
    const ana = openView(server);
    await server.quiet(false);
    ana.type(0, 5, "!");
    await vi.advanceTimersByTimeAsync(COLLECT_MS + 1);
    return { server, ana };
  }

  it("has three seconds to say something when the network is back and something is unsent", async () => {
    const { server, ana } = await waiting();
    ana.session.wake();
    vi.advanceTimersByTime(DOUBT_MS - 1);
    expect(server.sockets[0]?.ended).toBeNull();
    vi.advanceTimersByTime(1);
    expect(server.sockets[0]?.ended).toBe("browser");
  });

  it("is kept when it says anything in that time", async () => {
    const { server, ana } = await waiting();
    ana.session.wake();
    vi.advanceTimersByTime(DOUBT_MS - 1000);
    server.ping();
    await server.quiet(false);
    vi.advanceTimersByTime(DOUBT_MS);
    expect(server.sockets[0]?.ended).toBeNull();
  });

  it("is left alone when nothing is unsent and the server was heard a moment ago", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    const ana = openView(server);
    await server.quiet(false);
    ana.session.wake();
    vi.advanceTimersByTime(DOUBT_MS * 2);
    expect(server.last.ended).toBeNull();
  });

  it("is doubted without anything unsent once the server is overdue", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    const ana = openView(server);
    await server.quiet(false);
    vi.advanceTimersByTime(KEEP_ALIVE_MS + 1);
    ana.session.wake();
    vi.advanceTimersByTime(DOUBT_MS);
    expect(server.sockets[0]?.ended).toBe("browser");
  });

  /** Ana with everything stored, and a server that takes what she sends and says nothing more. */
  async function dead() {
    vi.useFakeTimers();
    const server = new FakeServer();
    const ana = openView(server);
    await server.quiet(false);
    server.isSwallowing = true;
    return { server, ana };
  }

  /** Types a letter every 300 ms for so long, and says after how long the socket was replaced. */
  function typeUntilReplaced(server: FakeServer, ana: ReturnType<typeof openView>, ms: number) {
    for (let at = 0; at < ms; at += 300) {
      if (server.sockets[0]?.ended !== null) return at;
      ana.type(0, 5, "x");
      vi.advanceTimersByTime(300);
    }
    return null;
  }

  it("is not kept alive by steady typing: three seconds after the first doubt it is replaced", async () => {
    const { server, ana } = await dead();
    vi.advanceTimersByTime(KEEP_ALIVE_MS + 1);
    const after = typeUntilReplaced(server, ana, 30_000);
    expect(after).toBeGreaterThanOrEqual(DOUBT_MS);
    expect(after).toBeLessThan(DOUBT_MS + 600);
  });

  it("is doubted by the first letter after a waking, though nothing was unsent then", async () => {
    const { server, ana } = await dead();
    ana.session.wake();
    vi.advanceTimersByTime(5000);
    expect(server.sockets[0]?.ended).toBeNull();
    ana.type(0, 5, "x");
    vi.advanceTimersByTime(DOUBT_MS - 1);
    expect(server.sockets[0]?.ended).toBeNull();
    vi.advanceTimersByTime(1);
    expect(server.sockets[0]?.ended).toBe("browser");
  });

  it("is trusted again once the server has spoken after the waking", async () => {
    vi.useFakeTimers();
    const server = new FakeServer({ autosave: false });
    const ana = openView(server);
    await server.quiet(false);
    ana.session.wake();
    server.ping();
    await server.quiet(false);
    ana.type(0, 5, "x");
    vi.advanceTimersByTime(DOUBT_MS * 2);
    expect(server.sockets[0]?.ended).toBeNull();
  });

  it("is doubted when the clock of the day says that the computer slept, though the page's clock stood still", async () => {
    const { server, ana } = await dead();
    // Eight hours, of which the clock that runs with the page counted none.
    const real = Date.now.bind(Date);
    vi.spyOn(Date, "now").mockImplementation(() => real() + 8 * 3_600_000);
    ana.type(0, 5, "x");
    vi.advanceTimersByTime(DOUBT_MS);
    expect(server.sockets[0]?.ended).toBe("browser");
  });

  it("never has its end moved further away by a doubt", async () => {
    const { server, ana } = await dead();
    ana.session.wake();
    ana.type(0, 5, "x");
    vi.advanceTimersByTime(DOUBT_MS - 100);
    ana.session.wake();
    ana.type(0, 5, "y");
    vi.advanceTimersByTime(100);
    expect(server.sockets[0]?.ended).toBe("browser");
  });

  it("is replaced at once while it is still opening", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    server.isSwallowing = true;
    const ana = openView(server);
    await server.quiet(false);
    server.isSwallowing = false;
    ana.session.wake();
    await server.quiet(false);
    expect(server.sockets.map(({ ended }) => ended)).toEqual(["browser", null]);
    expect(ana.lines()).toEqual(["first", "second"]);
  });
});

describe("somebody who goes on typing without a connection", () => {
  it("is told that nothing is saved two seconds after the first letter, not after the last", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    const ana = openView(server);
    await server.quiet(false);
    server.isUp = false;
    server.closeAll(1006);
    await server.quiet(false);
    const said: string[] = [];
    for (let at = 0; at < 6000; at += 300) {
      ana.type(0, 5, "x");
      await vi.advanceTimersByTimeAsync(300);
      said.push(ana.save().is);
    }
    // Seven letters in two seconds, and from then on the truth.
    expect(said.indexOf("unsaved")).toBe(6);
    expect(said.slice(6)).not.toContain("saving");
    expect(ana.save()).toMatchObject({ is: "unsaved", why: "offline" });
  });
});

describe("a word that is composed for long", () => {
  it("is not reported as trouble: the two seconds begin when it is finished", async () => {
    vi.useFakeTimers();
    const server = new FakeServer({ autosave: false });
    const ana = openView(server);
    await server.quiet(false);
    const gate = ana.session.view.body?.gate;
    gate?.begin();
    ana.type(0, 5, "日本語");
    vi.advanceTimersByTime(4000);
    expect(ana.save()).toEqual({ is: "saving" });
    gate?.end();
    vi.advanceTimersByTime(1900);
    expect(ana.save()).toEqual({ is: "saving" });
    vi.advanceTimersByTime(200);
    expect(ana.save()).toMatchObject({ is: "unsaved" });
  });
});

describe("a page without a connection and without changes of its own", () => {
  /** Ana with everything stored, on a clock that the test moves, and what her page said. */
  async function reading() {
    vi.useFakeTimers();
    const server = new FakeServer();
    const ana = openView(server);
    await server.quiet(false);
    const said: string[] = [];
    ana.session.subscribe(() => {
      const { is } = ana.save();
      if (said.at(-1) !== is) said.push(is);
    });
    return { server, ana, said };
  }

  it("says after two seconds that it is cut off, by itself, and Saved again once it has caught up", async () => {
    const { server, ana, said } = await reading();
    server.isUp = false;
    server.closeAll(1006);
    await server.quiet(false);
    expect(ana.save()).toEqual({ is: "saved" });
    await vi.advanceTimersByTimeAsync(UNSAVED_AFTER - 100);
    expect(ana.save()).toEqual({ is: "saved" });
    await vi.advanceTimersByTimeAsync(100);
    // Nobody had to ask: the page was told to look again.
    expect(said).toEqual(["saved", "cut_off"]);

    server.isUp = true;
    const other = openView(server, { who: ben });
    await server.quiet(false);
    other.type(1, 6, " by Ben");
    await vi.advanceTimersByTimeAsync(COLLECT_MS + 1);
    ana.session.wake();
    await server.quiet(false);
    expect(ana.lines()).toEqual(["first", "second by Ben"]);
    expect(said).toEqual(["saved", "cut_off", "saved"]);
  });

  it("says nothing when the connection is back within two seconds", async () => {
    const { server, ana, said } = await reading();
    server.closeAll(1012);
    await server.quiet(false);
    await vi.advanceTimersByTimeAsync(UNSAVED_AFTER - 500);
    ana.session.wake();
    await server.quiet(false);
    await vi.advanceTimersByTimeAsync(UNSAVED_AFTER);
    expect(ana.save()).toEqual({ is: "saved" });
    expect(said.filter((is) => is === "cut_off")).toEqual([]);
  });

  it("says that her own words are not saved rather than this, when she types meanwhile", async () => {
    const { server, ana } = await reading();
    server.isUp = false;
    server.closeAll(1006);
    await server.quiet(false);
    await vi.advanceTimersByTimeAsync(UNSAVED_AFTER);
    expect(ana.save()).toEqual({ is: "cut_off", why: "offline" });
    ana.type(0, 5, "!");
    expect(ana.save()).toEqual({ is: "saving" });
    await vi.advanceTimersByTimeAsync(UNSAVED_AFTER);
    expect(ana.save()).toMatchObject({ is: "unsaved", why: "offline" });
  });
});
