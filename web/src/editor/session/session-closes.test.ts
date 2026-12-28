import { describe, expect, it, vi } from "vitest";

import { countSignIn, sessionOver } from "@/lib/session-end";

import { ben, FakeServer } from "./testing/fake-server";
import { openView, type PageView } from "./testing/view";
import { madeId } from "../schema/ids";
import { DOC_SCHEMA_VERSION } from "../schema/nodes";

async function opened(options: ConstructorParameters<typeof FakeServer>[0] = {}) {
  const server = new FakeServer(options);
  const ana = openView(server);
  await server.quiet();
  return { server, ana };
}

const clientOf = (view: PageView) => view.session.view.body?.doc.clientID;

/** The connection breaks, and Ana types before it is back. */
async function typedOffline(server: FakeServer, ana: PageView, text = " unsent") {
  server.closeAll(1006);
  await server.quiet();
  expect(ana.session.view.phase).toEqual({ is: "offline", waiting: "retry" });
  ana.type(0, 5, text);
}

describe("a client id that is somebody else's (4409)", () => {
  it("is changed for another one on a new page view, and nobody sees it", async () => {
    const server = new FakeServer();
    server.claimsNext = true;
    const ana = openView(server);
    await server.quiet();
    expect(server.sockets.map(({ ended }) => ended)).toEqual([4409, null]);
    const [first, second] = server.sockets.map(({ clientId }) => clientId);
    expect(second).not.toBe(first);
    expect(ana.offers).toEqual([]);
    expect(ana.lines()).toEqual(["first", "second"]);
    expect(ana.save()).toEqual({ is: "saved" });
  });

  it("with unsent changes: they are offered, and only then the document is given up", async () => {
    const { server, ana } = await opened();
    const before = clientOf(ana);
    await typedOffline(server, ana);
    server.claimsNext = true;
    ana.session.wake();
    await server.quiet();
    expect(ana.offers).toEqual([
      expect.objectContaining({ why: "id_taken", text: " unsent", others: 0 }),
    ]);
    // What was typed stays to be read until the new document has its text. For a moment it still
    // takes typing, which is for the new one.
    expect(ana.lines()).toEqual(["first unsent", "second"]);
    expect(ana.session.view.typing).toBe("held");
    // And nothing says "Saved" next to words that are saved nowhere.
    expect(ana.save()).toEqual({ is: "opening" });
    // The connection had failed before, so the next try waits. Here the network says it is back.
    ana.session.wake();
    await server.quiet();
    expect(clientOf(ana)).not.toBe(before);
    expect(ana.lines()).toEqual(["first", "second"]);
    expect(server.text()).toEqual(["first", "second"]);
    expect(ana.save()).toEqual({ is: "saved" });
    expect(server.complaints).toEqual([]);
  });
});

describe("a page that started over (4412)", () => {
  it("without unsent changes: a fresh document, and the text stays on screen meanwhile", async () => {
    const { server, ana } = await opened();
    const shown: boolean[] = [];
    ana.session.subscribe(() => shown.push(ana.session.view.body !== null));
    server.startOver();
    await server.quiet();
    expect(shown).not.toContain(false);
    expect(ana.offers).toEqual([]);
    expect(ana.lines()).toEqual(["first", "second"]);
    expect(server.last.joins[0]?.point).toBeNull();
    ana.type(0, 5, "!");
    await server.quiet();
    expect(server.text()).toEqual(["first!", "second"]);
  });

  it("with unsent changes: the offer names the words and counts the rest", async () => {
    const { server, ana } = await opened();
    await typedOffline(server, ana, " words");
    // A deletion has no words to show.
    ana.editor.commands.deleteRange({ from: 1, to: 3 });
    await server.quiet();
    server.startOver();
    ana.session.wake();
    await server.quiet();
    expect(ana.offers).toEqual([
      expect.objectContaining({ why: "started_over", text: " words", others: 1 }),
    ]);
    ana.session.wake();
    await server.quiet();
    expect(ana.lines()).toEqual(["first", "second"]);
  });
});

describe("text that the guard has rescued and not placed yet", () => {
  it("goes on into the document that takes the place of the one given up", async () => {
    const { server, ana } = await opened();
    const { body } = ana.session.view;
    if (!body) throw new Error("The page has no text");
    // As when a block was moved under her last letter, and the move waits for a change before it.
    vi.spyOn(body.guard, "held").mockReturnValue([
      {
        client: body.doc.clientID,
        erased: [],
        blockId: madeId("a"),
        indent: 0,
        context: { before: Array.from("first"), after: [], offset: 5 },
        after: null,
        pieces: [{ clock: 0, piece: { type: "text", text: "!", marks: {} } }],
      },
    ]);
    server.startOver();
    await server.quiet();
    expect(ana.lines().join("")).toContain("!");
    expect(server.text().join("")).toContain("!");
    expect(ana.save()).toEqual({ is: "saved" });
  });
});

describe("a server that was put back to an older state", () => {
  it("says so (history 1): the whole page is offered, and the document is given up", async () => {
    const { server, ana } = await opened();
    ana.type(0, 5, " saved");
    await server.quiet();
    expect(ana.save()).toEqual({ is: "saved" });
    server.restoreBackup(0);
    await server.quiet();
    ana.session.wake();
    await server.quiet();
    expect(ana.offers).toEqual([
      expect.objectContaining({ why: "restored", text: "first saved\nsecond", others: 0 }),
    ]);
    expect(ana.lines()).toEqual(["first", "second"]);
    // Nothing of the old document was sent: it would be written under other people's names.
    expect(server.sockets.flatMap(({ sentUpdates }) => sentUpdates)).toHaveLength(1);
    expect(server.text()).toEqual(["first", "second"]);
  });

  /** Ana's text is stored, the backup loses it, others write on, and the log is cleaned. */
  async function cleaned(server: FakeServer, ana: PageView, loses: boolean) {
    ana.type(0, 5, " mine");
    await server.quiet();
    server.closeAll(1006);
    await server.quiet();
    if (loses) server.restoreBackup(0);
    const other = openView(server, { who: ben });
    await server.quiet();
    for (const word of [" a", " b", " c"]) {
      other.type(1, 6, word);
      await server.quiet();
    }
    other.close();
    server.clean();
  }

  it("cannot tell (history 2), and only this person's own saved text is missing", async () => {
    const { server, ana } = await opened();
    await cleaned(server, ana, true);
    ana.session.wake();
    await server.quiet();
    expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([
      ["restored", "first mine\nsecond"],
    ]);
    expect(ana.lines()).toEqual(["first", "second c b a"]);
  });

  it("cannot tell (history 2), and nothing is missing: the page goes on", async () => {
    const { server, ana } = await opened();
    await cleaned(server, ana, false);
    ana.type(0, 0, "and ");
    ana.session.wake();
    await server.quiet();
    expect(ana.offers).toEqual([]);
    expect(ana.lines()).toEqual(["and first mine", "second c b a"]);
    expect(server.text()).toEqual(["and first mine", "second c b a"]);
    expect(ana.save()).toEqual({ is: "saved" });
  });
});

describe("without a connection", () => {
  it("keeps what is typed, and sends it after the catch-up when it is back", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    await typedOffline(server, ana, " offline");
    ana.type(0, 13, " twice");
    expect(ana.save()).toEqual({ is: "saving" });
    other.session.wake();
    await server.quiet();
    other.type(1, 6, " meanwhile");
    await server.quiet();
    ana.session.wake();
    await server.quiet();
    const back = server.sockets.at(-1);
    expect(back?.kinds).toEqual(["join", "update"]);
    expect(back?.joins[0]?.point).not.toBeNull();
    expect(ana.lines()).toEqual(["first offline twice", "second meanwhile"]);
    expect(server.text()).toEqual(["first offline twice", "second meanwhile"]);
    expect(ana.save()).toEqual({ is: "saved" });
    expect(ana.offers).toEqual([]);
    expect(server.complaints).toEqual([]);
  });

  it("sends a change again, byte for byte, that the server took and did not store", async () => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, "!");
    await server.quiet();
    server.crash();
    await server.quiet();
    ana.session.wake();
    await server.quiet();
    const [first, second] = server.sockets.map(({ sentUpdates }) => sentUpdates);
    expect(second).toEqual(first);
    expect(first).toHaveLength(1);
    server.save();
    await server.quiet();
    expect(server.text()).toEqual(["first!", "second"]);
    expect(ana.save()).toEqual({ is: "saved" });
  });

  it("asks for the page when the socket closes twice before it was ever ready", async () => {
    const server = new FakeServer();
    server.isUp = false;
    const ana = openView(server, { answer: "missing" });
    await server.quiet();
    expect(ana.told.asked).toBe(0);
    ana.session.wake();
    await server.quiet();
    expect(ana.told.asked).toBe(1);
    expect(ana.session.view.phase).toEqual({ is: "stopped", why: "gone" });
    expect(ana.save()).toEqual({ is: "stopped", why: "gone", unsent: null });
  });
});

describe("a session that ended (4401)", () => {
  it("keeps the page, offers what is unsent, and only then says that somebody has to sign in", async () => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, " mine");
    await server.quiet();
    server.closeAll(4401);
    await server.quiet();
    expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([["signed_out", " mine"]]);
    expect(ana.told.signedOut).toBe(1);
    expect(ana.lines()).toEqual(["first mine", "second"]);
    // The network coming back changes nothing: a person has to.
    ana.session.wake();
    await server.quiet();
    expect(server.sockets).toHaveLength(1);
  });

  it("goes on with the page and its changes when the same person is back", async () => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, " mine");
    await server.quiet();
    server.closeAll(4401);
    await server.quiet();
    server.autosave = true;
    ana.session.resume();
    await server.quiet();
    expect(server.text()).toEqual(["first mine", "second"]);
    expect(ana.save()).toEqual({ is: "saved" });
    expect(ana.offers).toHaveLength(1);
  });

  it("takes no more typing, says that the person is signed out, and never that the connection is gone", async () => {
    const { server, ana } = await opened();
    server.closeAll(4401);
    await server.quiet();
    expect(ana.session.view.typing).toBe("closed");
    expect(ana.save()).toEqual({ is: "signed_out" });
    expect(ana.offers).toEqual([]);
  });

  it("is believed when the app says it, before this page's own socket has heard", async () => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, " mine");
    await server.quiet();
    sessionOver.set(true);
    expect(ana.session.view.typing).toBe("closed");
    expect(ana.save()).toEqual({ is: "signed_out" });
    expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([["signed_out", " mine"]]);
    // The socket hears it later: the same words are not offered a second time.
    server.closeAll(4401);
    await server.quiet();
    expect(ana.offers).toHaveLength(1);
    sessionOver.set(false);
  });

  it("is not asked about again when somebody signed in between the old socket's end and its word", async () => {
    const { server, ana } = await opened();
    // Another tab signed in again: every socket that opens from now on has the new session.
    countSignIn();
    server.closeAll(4401);
    await server.quiet();
    expect(ana.told.signedOut).toBe(0);
    expect(ana.session.view.phase.is).toBe("live");
    expect(server.sockets).toHaveLength(2);
  });
});

describe("a page that may not be read any more (4403, 4404)", () => {
  it.each([
    [4403, " mine"],
    // A page that is gone is offered whole: this tab has the last of it.
    [4404, "first mine\nsecond"],
  ])("%i: shows nothing of it, and offers what was unsent", async (code, offered) => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, " mine");
    await server.quiet();
    server.closeAll(code);
    await server.quiet();
    expect(ana.offers.map(({ text }) => text)).toEqual([offered]);
    expect(ana.session.view.body).toBeNull();
    expect(ana.hasText).toBe(false);
    ana.session.wake();
    await server.quiet();
    expect(server.sockets).toHaveLength(1);
  });

  it("without unsent changes there is nothing to offer of a page that may not be read", async () => {
    const { server, ana } = await opened();
    server.closeAll(4403);
    await server.quiet();
    expect(ana.offers).toEqual([]);
    expect(ana.session.view.body).toBeNull();
  });
});

describe("a page view that has to stop", () => {
  it.each([
    [4400, "invalid"],
    [4410, "unreadable"],
    [4413, "too_large"],
    [4507, "too_large_here"],
    [4426, "other_schema"],
  ] as const)("%i: keeps the text to read, takes no typing, and offers", async (code, why) => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, " mine");
    await server.quiet();
    server.closeAll(code);
    await server.quiet();
    expect(ana.offers.map((offer) => [offer.why, offer.text])).toEqual([[why, " mine"]]);
    expect(ana.lines()).toEqual(["first mine", "second"]);
    expect(ana.session.view.typing).toBe("closed");
    expect(ana.save()).toEqual({ is: "stopped", why, unsent: { text: " mine", others: 0 } });
  });

  it("names the reason the server gave before it closed", async () => {
    const { server, ana } = await opened({ autosave: false });
    server.refuseNext("update_too_large", 4413);
    ana.type(0, 5, " mine");
    await server.quiet();
    expect(ana.save()).toMatchObject({ is: "stopped", why: "update_too_large" });
    expect(ana.offers.map((offer) => offer.why)).toEqual(["update_too_large"]);
  });

  it("joins a server of another schema version no further (4426)", async () => {
    const server = new FakeServer();
    server.schemaVersion = DOC_SCHEMA_VERSION + 1;
    const ana = openView(server);
    await server.quiet();
    expect(ana.save()).toEqual({ is: "stopped", why: "other_schema", unsent: null });
    expect(server.sockets).toHaveLength(1);
  });
});
