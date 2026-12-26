import { describe, expect, it } from "vitest";

import { openPool as open, page, typeInto, W } from "./testing/pool";

const waiting = { is: "offline", waiting: "room" };

describe("a page that the server has no room for, because the account has too much open (4429)", () => {
  it("has the pages closed that are only kept for a quick way back, and tries again at once", async () => {
    const { site, pool } = open();
    pool.hold(W, page(1)).release();
    pool.hold(W, page(2)).release();
    const wanted = pool.hold(W, page(3));
    await site.quiet();
    site.server(page(3)).closeAll(4429);
    await site.quiet();
    expect([1, 2].map((n) => pool.get(page(n)))).toEqual([null, null]);
    expect(site.server(page(3)).sockets).toHaveLength(2);
    expect(wanted.session.view.phase.is).toBe("live");
  });

  it("waits while nothing can be closed, and goes on when somebody leaves another page", async () => {
    const { site, pool } = open();
    const other = pool.hold(W, page(1));
    const wanted = pool.hold(W, page(2));
    await site.quiet();
    site.server(page(2)).closeAll(4429);
    await site.quiet();
    expect(wanted.session.view.phase).toEqual(waiting);
    expect(site.server(page(2)).sockets).toHaveLength(1);
    expect(pool.get(page(1))).not.toBeNull();

    other.release();
    await site.quiet();
    expect(pool.get(page(1))).toBeNull();
    expect(site.server(page(2)).sockets).toHaveLength(2);
    expect(wanted.session.view.phase.is).toBe("live");
  });

  it("keeps what was typed, on this page and on a page that nobody looks at, and saves it then", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const kept = pool.hold(W, page(1));
    const wanted = pool.hold(W, page(2));
    await site.quiet(false);
    typeInto(kept.session, " kept");
    typeInto(wanted.session, " mine");
    await site.quiet(false);
    kept.release();
    site.server(page(2)).closeAll(4429);
    await site.quiet(false);
    // A page with words that are not stored is never closed to make room.
    expect(pool.get(page(1))).toBe(kept.session);
    expect(wanted.session.view.save).toMatchObject({ is: "saving" });
    expect(wanted.session.hasUnsent).toBe(true);

    site.server(page(2)).autosave = true;
    wanted.session.wake();
    await site.quiet();
    expect(wanted.session.view.save).toEqual({ is: "saved" });
    expect(site.server(page(2)).text()[0]).toBe("first mine");
  });

  it("says so at once when nothing of the page is unsaved", async () => {
    const { site, pool } = open();
    const wanted = pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4429);
    await site.quiet();
    expect(wanted.session.view.save).toEqual({ is: "cut_off", why: "room" });
  });
});
