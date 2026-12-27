import { describe, expect, it } from "vitest";

import { board } from "./board";
import type { PageAnswer } from "./machine";
import { FakeServer } from "./testing/fake-server";
import { openPool as open, page, typeInto, W } from "./testing/pool";
import { openView } from "./testing/view";
import type { Maker } from "./view";

const offers = () => board.offers().map(({ why, text }) => [why, text]);

/** A page on screen with its text, made by `maker` as far as the tab has heard, or by nobody it knows. */
async function shown(
  maker: Maker | null,
  { typed = "", answer = "there" }: { typed?: string; answer?: PageAnswer } = {},
) {
  const { site, pool } = open(answer);
  site.options = { autosave: false };
  if (maker !== null) pool.heard(page(1), maker);
  const held = pool.hold(W, page(1));
  await site.quiet();
  if (typed !== "") typeInto(held.session, typed);
  await site.quiet();
  return { site, pool, held };
}

describe("a page that the person made and that does not exist any more (4404)", () => {
  it("has all the text that the tab had on offer, and the browser does not ask when all of it was saved", async () => {
    const { site, pool } = await shown("me");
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
    const { site, pool } = await shown("me", { typed: " mine" });
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone_own", "first mine\nsecond"]]);
    expect(pool.work().pages).toBe(1);
  });

  it("has it on offer too when the page view went first: a request had found no page before the socket said so", async () => {
    const { site, held } = await shown("me");
    held.release();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone_saved", "first\nsecond"]]);
  });

  it("offers nothing of a page that was never on screen: one that was opened ahead, with all of it saved", async () => {
    const { site, pool } = open();
    pool.heard(page(1), "me");
    pool.prefetch(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([]);
  });

  it("has it on offer once somebody has looked at a page that was opened ahead", async () => {
    const { site, pool } = open();
    pool.heard(page(1), "me");
    pool.prefetch(W, page(1));
    await site.quiet();
    pool.hold(W, page(1)).release();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone_saved", "first\nsecond"]]);
  });

  it("offers nothing of a page that was left before its text came", async () => {
    const { site, pool } = open();
    pool.heard(page(1), "me");
    pool.hold(W, page(1)).release();
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([]);
  });

  it("offers nothing of a page whose text had not come yet", async () => {
    const server = new FakeServer();
    server.isAnswering = false;
    const ana = openView(server, { maker: "me" });
    await server.quiet();
    server.closeAll(4404);
    await server.quiet();
    expect(ana.offers).toEqual([]);
  });
});

describe("a page that somebody else made and that does not exist any more (4404)", () => {
  it("has only the person's own unsent words on offer, as a page that may not be read any more", async () => {
    const { site, pool } = await shown("another", { typed: " mine" });
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone", " mine"]]);
    expect(pool.work().pages).toBe(1);
  });

  it("has nothing on offer when all of it was saved, although it was on screen", async () => {
    const { site, pool } = await shown("another");
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([]);
    expect(pool.work().pages).toBe(0);
  });

  it("is what a page is taken for whose maker the tab has not heard", async () => {
    const { site } = await shown(null, { typed: " mine" });
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([["gone", " mine"]]);
  });

  it("is what every page is taken for once the pages were dropped for another person", async () => {
    const { site, pool } = await shown("me");
    pool.drop();
    pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(offers()).toEqual([]);
  });
});

/**
 * The tab had no connection. When it has one again the socket is refused without a word, and the
 * page, asked for, is "not found". The server says so of a page that was deleted, of one that a
 * restored backup does not have, and of one that the person may not read any more.
 */
describe("a page that is not found when the tab comes back: gone, or access to it was taken away", () => {
  async function comesBack({ site, held }: Awaited<ReturnType<typeof shown>>) {
    const server = site.server(page(1));
    server.isUp = false;
    server.closeAll(1006);
    await site.quiet();
    // Twice refused before it is ready again, and it asks.
    for (let tries = 0; tries < 2; tries += 1) {
      held.session.wake();
      await site.quiet();
    }
    expect(held.session.view.phase).toEqual({ is: "stopped", why: "gone" });
  }

  it("of an own page: all the text that the tab had, with what was never saved", async () => {
    const tab = await shown("me", { typed: " mine", answer: "missing" });
    await comesBack(tab);
    expect(offers()).toEqual([["gone_own", "first mine\nsecond"]]);
  });

  it("of an own page with all of it saved: all the text, and nothing to ask about", async () => {
    const tab = await shown("me", { answer: "missing" });
    await comesBack(tab);
    expect(offers()).toEqual([["gone_saved", "first\nsecond"]]);
    expect(tab.pool.work().pages).toBe(0);
  });

  it("of somebody else's page: only the person's own unsent words", async () => {
    const tab = await shown("another", { typed: " mine", answer: "missing" });
    await comesBack(tab);
    expect(offers()).toEqual([["gone", " mine"]]);
  });

  it("of somebody else's page with all of it saved: nothing", async () => {
    const tab = await shown("another", { answer: "missing" });
    await comesBack(tab);
    expect(offers()).toEqual([]);
  });
});

describe("a page that may not be read any more (4403)", () => {
  it("has only the person's own unsent words on offer, also of a page that the person made", async () => {
    const { site } = await shown("me", { typed: " mine" });
    site.server(page(1)).closeAll(4403);
    await site.quiet();
    expect(offers()).toEqual([["forbidden", " mine"]]);
  });

  it("has nothing on offer when all of it was saved", async () => {
    const { site } = await shown("me");
    site.server(page(1)).closeAll(4403);
    await site.quiet();
    expect(offers()).toEqual([]);
  });
});
