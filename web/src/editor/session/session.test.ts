import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import { moveUp } from "../flat/moving";
import { ben, FakeServer } from "./testing/fake-server";
import { openView } from "./testing/view";
import { DOC_SCHEMA_VERSION } from "../schema/nodes";

/** A server and Ana with the page open, caught up. */
async function opened(options: ConstructorParameters<typeof FakeServer>[0] = {}) {
  const server = new FakeServer(options);
  const ana = openView(server);
  await server.quiet();
  return { server, ana };
}

describe("a session", () => {
  it("joins first, shows the text at ready, and may be typed in from then on", async () => {
    const server = new FakeServer();
    const ana = openView(server);
    expect(ana.save()).toEqual({ is: "opening" });
    expect(ana.hasText).toBe(false);
    await server.quiet();
    expect(server.last.kinds).toEqual(["join"]);
    const [join] = server.last.joins;
    expect(join).toMatchObject({ schemaVersion: DOC_SCHEMA_VERSION, point: null });
    expect(ana.lines()).toEqual(["first", "second"]);
    expect(ana.session.view.typing).toBe("open");
    expect(ana.save()).toEqual({ is: "saved" });
    expect(server.complaints).toEqual([]);
  });

  it("says Saving until the server has stored a change, and Saved only then", async () => {
    const { server, ana } = await opened({ autosave: false });
    ana.type(0, 5, "!");
    expect(ana.save()).toEqual({ is: "saving" });
    await server.quiet();
    expect(server.last.kinds).toEqual(["join", "update"]);
    expect(ana.save()).toEqual({ is: "saving" });
    expect(server.text()).toEqual(["first", "second"]);
    server.save();
    await server.quiet();
    expect(ana.save()).toEqual({ is: "saved" });
    expect(server.text()).toEqual(["first!", "second"]);
  });

  it("tells the guard which of its changes are stored, also when somebody types on", async () => {
    const { server, ana } = await opened({ autosave: false });
    const { body } = ana.session.view;
    if (!body) throw new Error("There is a page");
    const stored = vi.spyOn(body.guard, "stored");
    ana.type(0, 5, "!");
    await server.quiet();
    server.save();
    ana.type(0, 6, "?");
    await server.quiet(false);
    expect(stored).toHaveBeenLastCalledWith({ except: 1 });
    await server.quiet();
    server.save();
    await server.quiet();
    expect(stored).toHaveBeenLastCalledWith({ except: 0 });
  });

  it("shows what somebody else typed once it is stored", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    other.type(1, 6, " line");
    await server.quiet();
    expect(ana.lines()).toEqual(["first", "second line"]);
    ana.type(0, 0, "the ");
    await server.quiet();
    expect(other.lines()).toEqual(["the first", "second line"]);
    expect(server.text()).toEqual(["the first", "second line"]);
    expect(server.complaints).toEqual([]);
  });

  it("sends only what it changed itself, as the editor made it", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    // Ben deletes a word and types. Ana hears of both, and then types herself.
    other.editor.commands.deleteRange({ from: 1, to: 6 });
    other.type(1, 0, "Ben ");
    await server.quiet();
    expect(ana.lines()).toEqual(["", "Ben second"]);
    ana.type(1, 10, " Ana");
    await server.quiet();
    const mine = server.sockets[0]?.sentUpdates ?? [];
    expect(mine).toHaveLength(1);
    const own = ana.session.view.body?.doc.clientID;
    for (const update of mine) {
      const { structs, ds } = Y.decodeUpdate(update);
      expect(new Set(structs.map(({ id }) => id.client))).toEqual(new Set([own]));
      // Nothing that she only heard of is named as deleted.
      expect(ds.clients.size).toBe(0);
    }
    expect(server.text()).toEqual(["", "Ben second Ana"]);
  });

  it("never turns the collecting of garbage on", async () => {
    const { ana } = await opened();
    expect(ana.session.view.body?.doc.gc).toBe(false);
  });
});

describe("text that somebody deletes without having seen it", () => {
  it("is put back by the page of its author, and named in front of the update that brings it", async () => {
    const { server, ana } = await opened({ autosave: false });
    const other = openView(server, { who: ben });
    await server.quiet();
    // Ana types into the first block while Ben moves it down. Neither has heard of the other.
    ana.type(0, 5, " words");
    other.run(1, moveUp);
    await server.quiet();
    server.save();
    await server.quiet();
    server.save();
    await server.quiet();
    expect(ana.lines()).toEqual(["second", "first words"]);
    expect(other.lines()).toEqual(["second", "first words"]);
    expect(server.text()).toEqual(["second", "first words"]);
    const kinds = server.sockets[0]?.kinds ?? [];
    expect(kinds).toEqual(["join", "update", "rescue", "update"]);
    expect(ana.save()).toEqual({ is: "saved" });
    expect(server.complaints).toEqual([]);
  });
});
