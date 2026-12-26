import { describe, expect, it } from "vitest";

import { board } from "./board";
import { FakeServer } from "./testing/fake-server";
import { openPool as open, page, typeInto, W } from "./testing/pool";
import { openView } from "./testing/view";

const offers = () => board.offers().map(({ why, text }) => [why, text]);

describe("a page that was on screen and does not exist any more (4404)", () => {
  it("has all the text that the tab had on offer, and the browser does not ask when all of it was saved", async () => {
    const { site, pool } = open();
    pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone_saved", "first\nsecond"]]);
    // It was saved, and then taken away with the page: nothing of it is unsaved work.
    expect(pool.work().pages).toBe(0);
    const leaving = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(leaving);
    expect(leaving.defaultPrevented).toBe(false);
  });

  it("has all of it on offer, with what was never saved, and the browser asks", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " mine");
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone", "first mine\nsecond"]]);
    expect(pool.work().pages).toBe(1);
  });

  it("has it on offer too when the page view went first: a request had found no page before the socket said so", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    held.release();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone_saved", "first\nsecond"]]);
  });

  it("offers nothing of a page that was never on screen: one that was opened ahead, with all of it saved", async () => {
    const { site, pool } = open();
    pool.prefetch(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([]);
  });

  it("has it on offer once somebody has looked at a page that was opened ahead", async () => {
    const { site, pool } = open();
    pool.prefetch(W, page(1));
    await site.quiet();
    pool.hold(W, page(1)).release();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone_saved", "first\nsecond"]]);
  });

  it("offers nothing of a page that was left before its text came", async () => {
    const { site, pool } = open();
    pool.hold(W, page(1)).release();
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([]);
  });

  it("offers nothing of a page whose text had not come yet", async () => {
    const server = new FakeServer();
    server.isAnswering = false;
    const ana = openView(server);
    await server.quiet();
    server.closeAll(4404);
    await server.quiet();
    expect(ana.offers).toEqual([]);
  });
});

describe("a page that may not be read any more (4403)", () => {
  it("has only the person's own unsent words on offer, as ever", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " mine");
    await site.quiet();
    site.server(page(1)).closeAll(4403);
    await site.quiet();
    expect(offers()).toEqual([["forbidden", " mine"]]);
  });

  it("has nothing on offer when all of it was saved", async () => {
    const { site, pool } = open();
    pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4403);
    await site.quiet();
    expect(offers()).toEqual([]);
  });
});
