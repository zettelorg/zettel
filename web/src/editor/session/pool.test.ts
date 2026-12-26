import { Editor } from "@tiptap/core";
import { afterEach, describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";
import { whenTestEnds } from "@/test/rest";

import { pageBodyOptions } from "../collab/body";
import { select } from "../fuzz/client";
import { board, KeptOpen } from "./board";
import { Pool, PREFETCH_MS, SETTLE_MS, WARM_PAGES } from "./pool";
import type { Session } from "./session";
import { FakeSite } from "./testing/fake-site";

const W = testId("WorkspaceId", 1);
const page = (n: number) => testId("PageId", n);

function open() {
  const site = new FakeSite();
  const pool = new Pool({ connect: site.connect, ask: () => Promise.resolve("there") });
  whenTestEnds(() => {
    pool.destroy();
    board.erase();
  });
  return { site, pool };
}

/** Types into the first line of a page that is open, as its editor would. */
function typeInto(session: Session, text: string): void {
  const { body } = session.view;
  if (body === null) throw new Error("The page has no text");
  const editor = new Editor({
    ...pageBodyOptions,
    element: document.createElement("div"),
    extensions: body.extensions,
  });
  select({ editor }, 0, 5);
  editor.view.dispatch(editor.state.tr.insertText(text));
  editor.destroy();
}

afterEach(() => vi.useRealTimers());

describe("the pages that are kept open", () => {
  it("are one session for a page, however many look at it", async () => {
    const { site, pool } = open();
    const first = pool.hold(W, page(1));
    const second = pool.hold(W, page(1));
    await site.quiet();
    expect(second.session).toBe(first.session);
    expect(site.server(page(1)).sockets).toHaveLength(1);
    first.release();
    second.release();
    expect(pool.has(page(1))).toBe(true);
  });

  it("are five at most: the one that was used longest ago is closed for a sixth", async () => {
    const { site, pool } = open();
    for (let n = 1; n <= WARM_PAGES; n += 1) pool.hold(W, page(n)).release();
    await site.quiet();
    expect(pool.size).toBe(WARM_PAGES);
    // The first is looked at again, so the second is the one that goes.
    pool.hold(W, page(1)).release();
    pool.hold(W, page(6));
    expect(pool.size).toBe(WARM_PAGES);
    expect(pool.has(page(2))).toBe(false);
    expect(pool.has(page(1))).toBe(true);
    expect(site.server(page(2)).last.ended).toBe("browser");
  });

  it("are never closed while somebody looks at them, even when they are more than five", () => {
    const { pool } = open();
    for (let n = 1; n <= WARM_PAGES + 2; n += 1) pool.hold(W, page(n));
    expect(pool.size).toBe(WARM_PAGES + 2);
  });

  it("stay open with changes that are not stored, whatever else is opened", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " unsent");
    held.release();
    for (let n = 2; n <= WARM_PAGES + 3; n += 1) pool.hold(W, page(n)).release();
    expect(pool.has(page(1))).toBe(true);
    expect(pool.hasUnsent).toBe(true);
    expect(pool.size).toBe(WARM_PAGES);
    // Once they are stored, it is a page like the others.
    site.server(page(1)).save();
    await site.quiet();
    pool.hold(W, page(20)).release();
    expect(pool.has(page(1))).toBe(false);
  });

  it("tell the board what each page says, and nothing of a page that was closed", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    expect(board.news(page(1)).save).toEqual({ is: "opening" });
    await site.quiet();
    expect(board.news(page(1)).save).toEqual({ is: "saved" });
    held.release();
    pool.drop();
    expect(board.news(page(1)).save).toEqual({ is: "opening" });
  });
});

describe("a page that has stopped", () => {
  it("gets a new start when it is opened again, and not its old end", async () => {
    const { site, pool } = open();
    const first = pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(first.session.view.phase).toEqual({ is: "stopped", why: "gone" });
    // While somebody looks at it, it is the page they see.
    const second = pool.hold(W, page(1));
    expect(second.session).toBe(first.session);
    first.release();
    expect(pool.has(page(1))).toBe(true);
    second.release();
    expect(pool.has(page(1))).toBe(false);
    const again = pool.hold(W, page(1));
    await site.quiet();
    expect(again.session).not.toBe(first.session);
    expect(again.session.view.save).toEqual({ is: "saved" });
  });

  it("stays as it is while it has changes that were not saved", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " unsent");
    await site.quiet();
    site.server(page(1)).closeAll(4400);
    await site.quiet();
    held.release();
    expect(pool.hold(W, page(1)).session).toBe(held.session);
    expect(held.session.unsent).toEqual({ text: " unsent", others: 0 });
  });
});

describe("a page that somebody points at", () => {
  it("is opened once, and caught up, without saying that anybody is there", async () => {
    const { site, pool } = open();
    pool.prefetch(W, page(1));
    pool.prefetch(W, page(1));
    await site.quiet();
    const server = site.server(page(1));
    expect(server.sockets).toHaveLength(1);
    expect(server.last.kinds).toEqual(["join"]);
    expect(server.last.presences).toEqual([]);
    expect(board.news(page(1)).save).toEqual({ is: "saved" });
  });

  it("is closed after fifteen seconds if nobody opened it", () => {
    vi.useFakeTimers();
    const { site, pool } = open();
    pool.prefetch(W, page(1));
    vi.advanceTimersByTime(PREFETCH_MS - 1);
    expect(pool.has(page(1))).toBe(true);
    vi.advanceTimersByTime(1);
    expect(pool.has(page(1))).toBe(false);
    expect(site.server(page(1)).last.ended).toBe("browser");
  });

  it("gives way to the next one that is pointed at", () => {
    const { pool } = open();
    pool.prefetch(W, page(1));
    pool.prefetch(W, page(2));
    expect(pool.has(page(1))).toBe(false);
    expect(pool.has(page(2))).toBe(true);
  });

  it("stays once it is opened: the click finds the socket that the pointer opened", async () => {
    vi.useFakeTimers();
    const { site, pool } = open();
    pool.prefetch(W, page(1));
    await site.quiet(false);
    const held = pool.hold(W, page(1));
    vi.advanceTimersByTime(PREFETCH_MS);
    pool.prefetch(W, page(2));
    expect(pool.has(page(1))).toBe(true);
    expect(site.server(page(1)).sockets).toHaveLength(1);
    expect(held.session.view.save).toEqual({ is: "saved" });
  });

  it("does not close a page that was open before, when the pointer goes elsewhere", () => {
    const { pool } = open();
    pool.hold(W, page(1)).release();
    pool.prefetch(W, page(1));
    pool.prefetch(W, page(2));
    expect(pool.has(page(1))).toBe(true);
  });
});

describe("closing all pages, as before signing out", () => {
  it("closes them without a question when everything is stored", async () => {
    const { site, pool } = open();
    pool.hold(W, page(1));
    pool.hold(W, page(2)).release();
    await site.quiet();
    await pool.closeAll();
    expect(pool.size).toBe(0);
    expect(board.leaving()).toBeNull();
    expect(site.server(page(1)).last.ended).toBe("browser");
  });

  it("gives changes on their way a moment to be stored", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " late");
    const closed = pool.closeAll();
    await site.quiet();
    expect(pool.size).toBe(1);
    site.server(page(1)).save();
    await closed;
    expect(pool.size).toBe(0);
    expect(board.leaving()).toBeNull();
  });

  /** A page with changes that the server does not store, and the question about them on screen. */
  async function asked() {
    vi.useFakeTimers();
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet(false);
    typeInto(held.session, " unsent");
    const closed = pool.closeAll();
    const outcome = closed.then(
      () => "closed",
      (error: unknown) => error,
    );
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    return { site, pool, outcome };
  }

  it("asks when something is not stored, with the words for copying", async () => {
    const { pool } = await asked();
    expect(board.leaving()?.unsent).toEqual([{ page: page(1), text: " unsent", others: 0 }]);
    expect(pool.size).toBe(1);
  });

  it("keeps everything open when the person stays", async () => {
    const { pool, outcome } = await asked();
    board.leaving()?.decide(false);
    expect(await outcome).toBeInstanceOf(KeptOpen);
    expect(pool.size).toBe(1);
    expect(pool.hasUnsent).toBe(true);
    expect(board.leaving()).toBeNull();
  });

  it("closes them when the person has decided to lose the changes", async () => {
    const { pool, outcome } = await asked();
    board.leaving()?.decide(true);
    expect(await outcome).toBe("closed");
    expect(pool.size).toBe(0);
  });
});

describe("when somebody else is at the browser", () => {
  it("drops every page without a question and without an offer", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " theirs");
    pool.drop();
    expect(pool.size).toBe(0);
    expect(board.offers()).toEqual([]);
    expect(board.leaving()).toBeNull();
  });
});

describe("before anybody is asked to sign in", () => {
  it("there is nothing to wait for when nothing is unsent", async () => {
    const { site, pool } = open();
    pool.hold(W, page(1));
    await site.quiet();
    expect(pool.beforeSignIn()).toBeNull();
    expect(board.offers()).toEqual([]);
  });

  it("what is unsent is offered, and the question waits until the offer is closed", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " mine");
    const waited = vi.fn();
    void pool.beforeSignIn()?.then(waited);
    const [offer] = board.offers();
    expect(offer).toMatchObject({ page: page(1), why: "signed_out", text: " mine" });
    await Promise.resolve();
    expect(waited).not.toHaveBeenCalled();
    board.closeOffer(offer?.id ?? 0);
    await Promise.resolve();
    expect(waited).toHaveBeenCalled();
    // The socket hears of the end only now. Nothing appears a second time.
    site.server(page(1)).closeAll(4401);
    await site.quiet();
    expect(board.offers()).toEqual([]);
  });

  it("goes on with every page once the same person is back", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4401);
    await site.quiet();
    expect(held.session.view.phase).toEqual({ is: "offline", waiting: "sign_in" });
    pool.resume();
    await site.quiet();
    expect(held.session.view.phase.is).toBe("live");
  });
});

describe("leaving the tab", () => {
  it("is asked about by the browser while something is not stored, and only then", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    const leave = () => {
      const event = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(leave()).toBe(false);
    typeInto(held.session, "!");
    expect(leave()).toBe(true);
    site.server(page(1)).save();
    await site.quiet();
    expect(leave()).toBe(false);
    pool.destroy();
    expect(leave()).toBe(false);
  });

  it("and coming back wakes every page that waits for its connection", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(1006);
    await site.quiet();
    expect(held.session.view.phase).toEqual({ is: "offline", waiting: "retry" });
    window.dispatchEvent(new Event("online"));
    await site.quiet();
    expect(held.session.view.phase.is).toBe("live");
  });
});
