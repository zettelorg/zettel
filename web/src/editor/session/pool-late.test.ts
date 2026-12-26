import { afterEach, describe, expect, it } from "vitest";

import { sessionOver } from "@/lib/session-end";

import { board } from "./board";
import { openPool as open, page, typeInto, W } from "./testing/pool";

afterEach(() => sessionOver.set(false));

/** A page that has started over, with words typed into the document that was given up. */
async function typedLate() {
  const { site, pool } = open();
  const held = pool.hold(W, page(1));
  await site.quiet();
  site.server(page(1)).isAnswering = false;
  site.server(page(1)).startOver();
  await site.quiet();
  typeInto(held.session, " late");
  expect(held.session.late.unsent).toEqual({ text: " late", others: 0 });
  expect(board.offers()).toEqual([]);
  return { site, pool, session: held.session };
}

describe("what was typed into a document that was given up a moment ago", () => {
  it("counts as work of the tab", async () => {
    const { pool } = await typedLate();
    expect(pool.work().pages).toBe(1);
  });

  it("is on offer before anybody is asked to sign in, and the question waits for it", async () => {
    const { pool } = await typedLate();
    const waiting = pool.beforeSignIn();
    expect(board.offers().map(({ why, text }) => [why, text])).toEqual([["started_over", " late"]]);
    expect(waiting).not.toBeNull();
  });

  it("is on offer at once when the app hears that the session is over", async () => {
    const { session } = await typedLate();
    sessionOver.set(true);
    expect(board.offers().map(({ text }) => text)).toEqual([" late"]);
    expect(session.late.unsent).toBeNull();
    expect(session.view.typing).toBe("closed");
  });

  it("is shown to nobody who is about to sign in as somebody else: only that there is something", async () => {
    const { pool } = await typedLate();
    void pool
      .leave("sign_in", () => Promise.resolve({ pages: 0, uploads: 0, silent: 0 }))
      .catch(() => undefined);
    await Promise.resolve();
    await Promise.resolve();
    const asked = board.leaving();
    expect(asked).toMatchObject({ way: "sign_in", unsent: [] });
    asked?.decide(false);
  });

  it("is shown to somebody who signs out: it is theirs", async () => {
    const { pool } = await typedLate();
    void pool
      .leave("sign_out", () => Promise.resolve({ pages: 0, uploads: 0, silent: 0 }))
      .catch(() => undefined);
    await Promise.resolve();
    await Promise.resolve();
    const asked = board.leaving();
    expect(asked?.unsent.map(({ text }) => text)).toEqual([" late"]);
    asked?.decide(false);
  });
});

describe("the door for a stopped page whose words the person has dealt with", () => {
  it("puts away the offer of the stop, and leaves an older one of the same page", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " older");
    await site.quiet();
    site.server(page(1)).startOver();
    await site.quiet();
    // The server stores what it had taken, and the new document comes.
    site.server(page(1)).save();
    await site.quiet();
    expect(held.session.view.typing).toBe("open");
    typeInto(held.session, " newer");
    await site.quiet();
    site.server(page(1)).closeAll(4400);
    await site.quiet();
    expect(board.offers().map(({ why, text }) => [why, text.trim()])).toEqual([
      ["started_over", "older"],
      ["invalid", "newer"],
    ]);
    pool.putAway(page(1));
    // The older words are nowhere else, and nobody has said that they were seen.
    expect(board.offers().map(({ text }) => text.trim())).toEqual(["older"]);
    expect(pool.work().pages).toBe(1);
    expect(pool.reopen(W, page(1))).toBe(true);
  });
});
