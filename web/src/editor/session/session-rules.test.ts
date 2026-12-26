import { afterEach, describe, expect, it, vi } from "vitest";

import { fromHex } from "./testing/hex";
import { PATIENCE } from "@/lib/patience";

import { SILENCE_MS } from "./link";
import { ana as anaPerson, ben, FakeServer } from "./testing/fake-server";
import { encodeMessage } from "./testing/server-codec";
import { openView } from "./testing/view";
import { COLLECT_MS } from "./unsettled";

async function opened(options: ConstructorParameters<typeof FakeServer>[0] = {}) {
  const server = new FakeServer(options);
  const ana = openView(server);
  await server.quiet();
  return { server, ana };
}

afterEach(() => vi.useRealTimers());

describe("changes that the server does not take", () => {
  it.each(["not_allowed", "paused"] as const)(
    "%s: are offered, stay on the page, and go again on the next socket",
    async (reason) => {
      const { server, ana } = await opened();
      server.refuseNext(reason);
      ana.type(0, 5, " one");
      await server.quiet();
      expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([["refused", " one"]]);
      expect(ana.save()).toEqual({
        is: "stopped",
        why: "refused",
        unsent: { text: " one", others: 0 },
      });
      // The socket stays open for reading, and takes nothing more.
      expect(server.last.isOpen).toBe(true);
      ana.type(0, 9, " two");
      await server.quiet();
      // The offer shows what is unsent now, and not what was when it first appeared.
      expect(ana.offers.at(-1)).toMatchObject({ why: "refused", text: " one two" });
      expect(server.last.kinds).toEqual(["join", "update"]);
      expect(ana.lines()).toEqual(["first one two", "second"]);
      // The person may write again: the server closes, and everything goes on a new socket.
      server.closeAll(1012);
      await server.quiet();
      expect(server.text()).toEqual(["first one two", "second"]);
      expect(ana.save()).toEqual({ is: "saved" });
    },
  );

  it("shows what is unsent now also when somebody else took the place of the words away", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    server.refuseNext("not_allowed");
    ana.type(0, 5, " one");
    await server.quiet();
    server.setLevel("view");
    await server.quiet();
    expect(ana.offers.at(-1)).toMatchObject({ text: " one", others: 0 });
    // Ben deletes the line. A reader's page repairs nothing, so her words go with it.
    other.editor.commands.deleteRange({ from: 0, to: 7 });
    await server.quiet();
    expect(ana.lines()).toEqual(["second"]);
    expect(ana.offers.at(-1)).toMatchObject({ why: "refused", text: "", others: 1 });
  });

  it("counts a change without words in the offer too, as soon as it is made", async () => {
    const { server, ana } = await opened();
    server.refuseNext("not_allowed");
    ana.type(0, 5, " one");
    await server.quiet();
    expect(ana.offers.at(-1)).toMatchObject({ text: " one", others: 0 });
    // Letters of the second line, which were stored: nothing to show for it but that it happened.
    ana.editor.commands.deleteRange({ from: 12, to: 14 });
    await server.quiet();
    expect(ana.lines()).toEqual(["first one", "cond"]);
    expect(ana.offers.at(-1)).toMatchObject({ why: "refused", text: " one", others: 1 });
  });

  it("counts as unsent for as long as a refusal stands, whatever is confirmed", async () => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, " kept");
    await server.quiet();
    server.refuseNext("paused");
    ana.type(1, 6, " refused");
    await server.quiet();
    server.save();
    await server.quiet();
    expect(ana.session.hasUnsent).toBe(true);
    expect(ana.save()).toMatchObject({ is: "stopped", unsent: { text: " refused" } });
  });
});

describe("somebody who may only read", () => {
  it("gets the text, cannot type, and sends no change", async () => {
    const server = new FakeServer();
    const reader = openView(server, { who: ben, level: "view" });
    const writer = openView(server);
    await server.quiet();
    expect(reader.lines()).toEqual(["first", "second"]);
    expect(reader.session.view.typing).toBe("closed");
    writer.type(0, 5, "!");
    await server.quiet();
    expect(reader.lines()).toEqual(["first!", "second"]);
    expect(server.sockets[0]?.kinds).toEqual(["join"]);
  });

  it("starts with a new document when the editor wrote something by itself that nobody was sent", async () => {
    const server = new FakeServer();
    const reader = openView(server, { who: ben, level: "view" });
    await server.quiet();
    const before = reader.session.document;
    // As an editor does that puts a first line into a page it finds empty.
    before.transact(() => before.getMap("own").set("made", 1));
    server.setLevel("edit", ben);
    await server.quiet();
    // That change is in no update: the document would never fit the server's again.
    expect(reader.session.document).not.toBe(before);
    expect(server.sockets).toHaveLength(2);
    expect(server.sockets.flatMap(({ kinds }) => kinds)).toEqual(["join", "join"]);
    expect(reader.offers).toEqual([]);
    expect(reader.lines()).toEqual(["first", "second"]);
  });

  it("can type as soon as the server says so, and no longer when it says so", async () => {
    const server = new FakeServer();
    const reader = openView(server, { who: ben, level: "view" });
    await server.quiet();
    server.setLevel("edit", ben);
    await server.quiet();
    expect(reader.session.view.typing).toBe("open");
    reader.type(0, 5, "?");
    await server.quiet();
    expect(server.text()).toEqual(["first?", "second"]);
    server.setLevel("comment", ben);
    await server.quiet();
    expect(reader.session.view.typing).toBe("closed");
  });
});

describe("what comes from the network", () => {
  it("reaches the document of somebody who may edit through the guard, and only through it", async () => {
    const server = new FakeServer();
    const writer = openView(server);
    const other = openView(server, { who: ben });
    await server.quiet();
    const body = writer.session.view.body;
    if (!body) throw new Error("no text");
    const guarded = vi.spyOn(body.guard, "applyBatch");
    const changes: boolean[] = [];
    body.doc.on("beforeTransaction", () => changes.push(guarded.mock.calls.length > 0));
    other.type(0, 5, "!");
    await server.quiet();
    expect(writer.lines()).toEqual(["first!", "second"]);
    expect(guarded).toHaveBeenCalledTimes(1);
    // Nothing changed the document before the guard was asked.
    expect(changes).not.toContain(false);
  });

  it("reaches the document of a reader past the guard: a repair is an edit", async () => {
    const server = new FakeServer();
    const reader = openView(server, { who: ben, level: "view" });
    const writer = openView(server);
    await server.quiet();
    const body = reader.session.view.body;
    if (!body) throw new Error("no text");
    const guarded = vi.spyOn(body.guard, "applyBatch");
    writer.type(0, 5, "!");
    await server.quiet();
    expect(reader.lines()).toEqual(["first!", "second"]);
    expect(guarded).not.toHaveBeenCalled();
  });
});

describe("a word that is being composed", () => {
  it("holds back what others wrote, and this page view's own changes, until it is finished", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    const gate = ana.session.view.body?.gate;
    gate?.begin();
    other.type(1, 6, " theirs");
    ana.type(0, 5, "に");
    await server.quiet();
    expect(ana.lines()).toEqual(["firstに", "second"]);
    expect(server.sockets[0]?.kinds).toEqual(["join"]);
    expect(ana.save()).toEqual({ is: "saving" });
    gate?.end();
    await server.quiet();
    await server.quiet();
    expect(ana.lines()).toEqual(["firstに", "second theirs"]);
    expect(server.text()).toEqual(["firstに", "second theirs"]);
    expect(ana.save()).toEqual({ is: "saved" });
  });
});

describe("a server that says nothing", () => {
  /** With a clock that the test moves. What the server sends still arrives by itself. */
  async function openedOnFakeClock(options: ConstructorParameters<typeof FakeServer>[0] = {}) {
    vi.useFakeTimers();
    const server = new FakeServer(options);
    const ana = openView(server);
    await server.quiet(false);
    return { server, ana };
  }

  it("is given up after 45 seconds, and asked again", async () => {
    const { server, ana } = await openedOnFakeClock();
    vi.advanceTimersByTime(SILENCE_MS - 1);
    expect(server.last.ended).toBeNull();
    vi.advanceTimersByTime(1);
    expect(server.sockets[0]?.ended).toBe("browser");
    expect(ana.session.view.phase).toEqual({ is: "offline", waiting: "retry" });
    ana.session.wake();
    await server.quiet(false);
    expect(server.sockets).toHaveLength(2);
    expect(ana.save()).toEqual({ is: "saved" });
  });

  it("is not waited for longer than a request when its socket does not even open", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    server.isSwallowing = true;
    const ana = openView(server);
    await server.quiet(false);
    vi.advanceTimersByTime(PATIENCE - 1);
    expect(server.last.ended).toBeNull();
    vi.advanceTimersByTime(1);
    expect(server.last.ended).toBe("browser");
    expect(ana.session.view.phase).toEqual({ is: "offline", waiting: "retry" });
    // The network is back: the next socket opens, and the text is there.
    server.isSwallowing = false;
    ana.session.wake();
    await server.quiet(false);
    expect(ana.lines()).toEqual(["first", "second"]);
  });

  it("is not given up while it says anything at all", async () => {
    const { server } = await openedOnFakeClock();
    vi.advanceTimersByTime(SILENCE_MS - 1000);
    server.ping();
    await server.quiet(false);
    vi.advanceTimersByTime(SILENCE_MS - 1000);
    expect(server.last.ended).toBeNull();
    vi.advanceTimersByTime(1000);
    expect(server.last.ended).toBe("browser");
  });

  it("says Not saved yet after two seconds, with the reason", async () => {
    const { server, ana } = await openedOnFakeClock({ autosave: false });
    ana.type(0, 5, "!");
    expect(ana.save()).toEqual({ is: "saving" });
    const seen: string[] = [];
    ana.session.subscribe(() => seen.push(ana.save().is));
    vi.advanceTimersByTime(1999);
    expect(ana.save()).toEqual({ is: "saving" });
    vi.advanceTimersByTime(1);
    expect(seen.at(-1)).toBe("unsaved");
    expect(ana.save()).toMatchObject({ is: "unsaved", why: "slow" });
    server.last.say(encodeMessage({ type: "storage", state: "degraded" }));
    await server.quiet(false);
    expect(ana.save()).toMatchObject({ is: "unsaved", why: "storage" });
    server.closeAll(1001);
    await server.quiet(false);
    expect(ana.save()).toMatchObject({ is: "unsaved", why: "offline" });
    // Never Saved by the clock alone.
    vi.advanceTimersByTime(60_000);
    expect(ana.save().is).toBe("unsaved");
  });

  it("says so by itself, to whoever listens, also for a second change after the first was stored", async () => {
    const { server, ana } = await openedOnFakeClock({ autosave: false });
    ana.type(0, 5, "!");
    vi.advanceTimersByTime(1500);
    server.save();
    await server.quiet(false);
    ana.type(0, 6, "?");
    const said: string[] = [];
    ana.session.subscribe(() => said.push(ana.session.view.save.is));
    vi.advanceTimersByTime(2000);
    // Nobody asked: the page was told.
    expect(said.at(-1)).toBe("unsaved");
  });

  it("does not take a clock of the day that goes back for a reason to wait", async () => {
    const { server, ana } = await openedOnFakeClock();
    const day = vi.spyOn(Date, "now");
    day.mockReturnValue(Date.now() - 3_600_000);
    ana.type(0, 5, "!");
    await vi.advanceTimersByTimeAsync(COLLECT_MS + 1);
    await server.quiet(false);
    expect(server.text()).toEqual(["first!", "second"]);
    expect(ana.save()).toEqual({ is: "saved" });
    day.mockRestore();
  });

  it("says Not saved yet two seconds after the oldest change that waits, not after the first ever", async () => {
    const { server, ana } = await openedOnFakeClock({ autosave: false });
    ana.type(0, 5, "!");
    vi.advanceTimersByTime(1500);
    server.save();
    await server.quiet(false);
    expect(ana.save()).toEqual({ is: "saved" });
    ana.type(0, 6, "?");
    vi.advanceTimersByTime(1500);
    expect(ana.save()).toEqual({ is: "saving" });
    vi.advanceTimersByTime(500);
    expect(ana.save()).toMatchObject({ is: "unsaved" });
  });
});

describe("a frame that cannot be read", () => {
  it("ends the socket, and the same is asked for again", async () => {
    const { server, ana } = await opened();
    server.last.say(fromHex("70"));
    await server.quiet();
    expect(server.sockets[0]?.ended).toBe("browser");
    ana.session.wake();
    await server.quiet();
    expect(ana.save()).toEqual({ is: "saved" });
    expect(server.sockets[1]?.joins[0]?.point).not.toBeNull();
  });

  it("is passed over when it is only a message of a kind this build does not know", async () => {
    const { server, ana } = await opened();
    server.last.say(fromHex("657b2274797065223a2278227d"));
    await server.quiet();
    expect(server.last.isOpen).toBe(true);
    ana.type(0, 5, "!");
    await server.quiet();
    expect(server.text()).toEqual(["first!", "second"]);
  });
});

describe("who else is on the page", () => {
  it("is everybody with it open, each once, without this page view", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    const tab = openView(server, { who: ben });
    await server.quiet();
    expect(ana.session.view.present).toEqual([ben]);
    expect(other.session.view.present).toEqual([anaPerson, ben]);
    tab.close();
    other.close();
    await server.quiet();
    expect(ana.session.view.present).toEqual([]);
  });

  it("says where this page view is only while somebody looks at it", async () => {
    const server = new FakeServer();
    const ana = openView(server);
    await server.quiet();
    expect(server.last.presences).toEqual(['{"cursor":null}']);
    ana.close();
    expect(server.last.presences).toEqual(['{"cursor":null}', "null"]);
  });

  it("sees somebody again at once who was gone for a moment", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    expect(ana.session.view.present).toEqual([ben]);
    // Ben's connection breaks and is back. Ana's stays.
    server.sockets[1]?.drop(1006);
    await server.quiet();
    other.session.wake();
    await server.quiet();
    expect(ana.session.view.present).toEqual([ben]);
    // And Ana, whose connection breaks, sees Ben again, whose numbers she had known.
    server.sockets[0]?.drop(1006);
    await server.quiet();
    ana.session.wake();
    await server.quiet();
    expect(ana.session.view.present).toEqual([ben]);
  });

  it("does not forget anybody by a timer: the server says who leaves", async () => {
    // y-protocols drops whoever was silent for 30 s, by a timer that it starts for every document.
    const started = vi.spyOn(globalThis, "setInterval");
    const stopped = vi.spyOn(globalThis, "clearInterval");
    const server = new FakeServer();
    openView(server);
    await server.quiet();
    // The timer of y-protocols runs every three seconds, and is the only one that does.
    const which = started.mock.calls.findIndex(([, every]) => every === 3000);
    expect(which).toBeGreaterThanOrEqual(0);
    const timer: unknown = started.mock.results[which]?.value;
    expect(stopped.mock.calls.some(([one]) => one === timer)).toBe(true);
  });

  it("forgets everybody when the connection is gone", async () => {
    const { server, ana } = await opened();
    openView(server, { who: ben });
    await server.quiet();
    expect(ana.session.view.present).toEqual([ben]);
    server.closeAll(1006);
    await server.quiet();
    expect(ana.session.view.present).toEqual([]);
  });
});
