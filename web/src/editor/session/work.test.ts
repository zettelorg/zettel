import { afterEach, describe, expect, it, vi } from "vitest";

import type { StoredFile } from "@/api/types";
import { sessionOver } from "@/lib/session-end";

import { sharedFiles } from "../ui/files/lazy";
import type { FileStore } from "../ui/files/store";
import { upload } from "../ui/files/uploads";
import { fetched } from "../ui/lazy";
import { board } from "./board";
import { isKept } from "./given-up";
import { SETTLE_MS } from "./leaving";
import type { Pool } from "./pool";
import type { FakeSite } from "./testing/fake-site";
import { openPool, page, typeInto, W } from "./testing/pool";
import { madeId } from "../schema/ids";

// What sends files is fetched when a page first has one, so no file is on its way before that.
await fetched(sharedFiles);

/**
 * Every letter that was typed and is not stored is either in a document that still sends, or in an
 * offer that shows what is unsent now. And nothing takes it out of the tab without a question that
 * shows it. This is every state such a letter can be in, against every way out of the tab.
 */

const WORDS = " kept-words";
const P = page(1);

interface Made {
  site: FakeSite;
  pool: Pool;
}

/** A page with the words typed and not stored, by whatever kept them from the server. */
async function typed(autosave: boolean): Promise<Made> {
  const { site, pool } = openPool();
  site.options = { autosave };
  const held = pool.hold(W, P);
  await site.quiet(false);
  typeInto(held.session, WORDS);
  await site.quiet(false);
  return { site, pool };
}

const files: FileStore = {
  page: P,
  url: () => "",
  list: () => Promise.resolve([]),
  copy: () => Promise.resolve([]),
  upload: () => new Promise<StoredFile>(() => undefined),
};

/** How the words, or a file, came to be unsaved. `words`: whether there are words to show. */
const STATES: Record<string, { words: boolean; make: () => Promise<Made> }> = {
  "on their way, the server slow": { words: true, make: () => typed(false) },
  "typed without a connection": {
    words: true,
    make: async () => {
      const made = await typed(false);
      made.site.server(P).closeAll(1006);
      await made.site.quiet(false);
      return made;
    },
  },
  "refused, the page going on": {
    words: true,
    make: async () => {
      const { site, pool } = openPool();
      const held = pool.hold(W, P);
      await site.quiet(false);
      site.server(P).refuseNext("paused");
      typeInto(held.session, WORDS);
      await site.quiet(false);
      return { site, pool };
    },
  },
  "the session ended": {
    words: true,
    make: async () => {
      const made = await typed(false);
      made.site.server(P).closeAll(4401);
      await made.site.quiet(false);
      return made;
    },
  },
  "the page stopped (4400)": {
    words: true,
    make: async () => {
      const made = await typed(false);
      made.site.server(P).closeAll(4400);
      await made.site.quiet(false);
      return made;
    },
  },
  "the page too large for this server (4507)": {
    words: true,
    make: async () => {
      const made = await typed(false);
      made.site.server(P).closeAll(4507);
      await made.site.quiet(false);
      return made;
    },
  },
  "the document given up (4412)": {
    words: true,
    make: async () => {
      const made = await typed(false);
      made.site.server(P).startOver();
      await made.site.quiet(false);
      return made;
    },
  },
  "the page out of reach (4404)": {
    words: true,
    make: async () => {
      const made = await typed(false);
      made.site.server(P).closeAll(4404);
      await made.site.quiet(false);
      return made;
    },
  },
  "a file on its way": {
    words: false,
    make: async () => {
      const { site, pool } = openPool();
      const held = pool.hold(W, P);
      await site.quiet(false);
      upload(held.session.document, files, madeId("a"), new File(["x"], "x.txt"));
      return { site, pool };
    },
  },
};

/** Where the words can be read at this moment: in the page's document, or on offer. */
function whereabouts(pool: Pool): string[] {
  const places: string[] = [];
  if (pool.get(P)?.unsent?.text.includes(WORDS) === true) places.push("document");
  if (board.offers().some(({ text }) => text.includes(WORDS))) places.push("offer");
  return places;
}

/** The ways out of the tab. Each answers whether the person was asked, or the work was kept. */
const WAYS: Record<string, (made: Made, words: boolean) => Promise<boolean>> = {
  "the tab is closed or loaded anew": () => {
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    return Promise.resolve(event.defaultPrevented);
  },
  "signing out in this tab": async ({ pool }, words) => {
    void pool.closeAll().catch(() => undefined);
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    const asked = board.leaving();
    const shows = asked?.unsent.some(({ text }) => text.includes(WORDS)) === true;
    const isShown = words ? shows : (asked?.uploads ?? 0) > 0;
    asked?.decide(false);
    return isShown && pool.get(P) !== null;
  },
  "signing out in another tab": ({ pool }) => {
    const { pages, uploads } = pool.work();
    return Promise.resolve(pages + uploads > 0);
  },
  "somebody is asked to sign in, who may be another person": ({ pool }, words) => {
    sessionOver.set(true);
    const held = pool.beforeSignIn();
    // A file cannot arrive without a session. The rule is about what was typed.
    return Promise.resolve(!words || (held !== null && whereabouts(pool).includes("offer")));
  },
  "other pages are opened, more than are kept": async ({ site, pool }, words) => {
    for (let n = 2; n <= 12; n += 1) pool.hold(W, page(n)).release();
    await site.quiet(false);
    return words ? whereabouts(pool).length > 0 : pool.get(P) !== null;
  },
  "the page starts over with a new document": async ({ site, pool }, words) => {
    site.server(P).isUp = true;
    site.server(P).startOver();
    pool.get(P)?.wake();
    await site.quiet(false);
    return !words || whereabouts(pool).includes("offer");
  },
};

afterEach(() => {
  sessionOver.set(false);
  vi.useRealTimers();
});

describe.each(Object.entries(STATES))("unsaved: %s", (_name, { words, make }) => {
  it.each(Object.entries(WAYS))("%s: it is asked about, or kept", async (_way, leave) => {
    vi.useFakeTimers();
    const made = await make();
    if (words) expect(whereabouts(made.pool)).not.toEqual([]);
    expect(await leave(made, words)).toBe(true);
  });

  it("counts as work of the tab, in one place, for everybody who asks", async () => {
    vi.useFakeTimers();
    const { pool } = await make();
    const { pages, uploads } = pool.work();
    expect(words ? pages : uploads).toBe(1);
  });
});

/** The page has a connection again, as far as the server lets it. */
async function back({ site, pool }: Made): Promise<void> {
  site.server(P).isUp = true;
  pool.get(P)?.resume();
  pool.get(P)?.wake();
  await site.quiet(false);
}

/** What happens next to a page that is open, in whatever state: what makes each of the states. */
const THEN: Record<keyof typeof STATES, (made: Made) => Promise<void>> = {
  "on their way, the server slow": back,
  "typed without a connection": async ({ site }) => {
    site.server(P).closeAll(1006);
    await site.quiet(false);
  },
  "refused, the page going on": async (made) => {
    await back(made);
    made.site.server(P).refuseNext("paused");
    const session = made.pool.get(P);
    if (session?.view.typing === "open") typeInto(session, "!");
    await made.site.quiet(false);
  },
  "the session ended": async (made) => {
    await back(made);
    made.site.server(P).closeAll(4401);
    await made.site.quiet(false);
  },
  "the page stopped (4400)": async (made) => {
    await back(made);
    made.site.server(P).closeAll(4400);
    await made.site.quiet(false);
  },
  "the page too large for this server (4507)": async (made) => {
    await back(made);
    made.site.server(P).closeAll(4507);
    await made.site.quiet(false);
  },
  "the document given up (4412)": async (made) => {
    await back(made);
    made.site.server(P).startOver();
    made.pool.get(P)?.wake();
    await made.site.quiet(false);
  },
  "the page out of reach (4404)": async (made) => {
    await back(made);
    made.site.server(P).closeAll(4404);
    await made.site.quiet(false);
  },
  "a file on its way": ({ pool }) => {
    const session = pool.get(P);
    if (session) upload(session.document, files, madeId("b"), new File(["y"], "y.txt"));
    return Promise.resolve();
  },
};

/** Puts away every offer whose text is still in its document, as somebody does who has read it. */
function putAway(): void {
  for (const offer of board.offers()) if (!isKept(offer)) board.closeOffer(offer.id);
}

/**
 * The words are in a document that still sends, or in an offer that is open, and the browser asks
 * before the tab goes.
 */
function safe(pool: Pool): boolean {
  const session = pool.get(P);
  const sends = session?.view.phase.is !== "stopped" && whereabouts(pool).includes("document");
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return (sends || whereabouts(pool).includes("offer")) && leaving.defaultPrevented;
}

/** A page that has stopped is dealt with by putting its offer away: that is its own test, below. */
const STOPPED = ["the page stopped (4400)", "the page too large for this server (4507)"];
const GOES_ON = Object.entries(STATES).filter(
  ([name, { words }]) => words && !STOPPED.includes(name),
);

describe.each(GOES_ON)("unsaved: %s, and its offer was put away", (_name, { make }) => {
  it.each(Object.entries(THEN))("then: %s: the words are still safe", async (_then, happen) => {
    vi.useFakeTimers();
    const made = await make();
    putAway();
    await happen(made);
    expect(safe(made.pool)).toBe(true);
  });
});

describe("text on offer that is nowhere else", () => {
  it("goes only when the person closes the offer, and with it the question about it", async () => {
    vi.useFakeTimers();
    const { pool } = await (STATES["the document given up (4412)"]?.make() ?? typed(false));
    expect(pool.work().pages).toBe(1);
    const [offer] = board.offers();
    expect(offer).toMatchObject({ why: "started_over", text: WORDS });
    board.closeOffer(offer?.id ?? 0);
    expect(pool.work().pages).toBe(0);
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
  });
});

describe("a page that has stopped", () => {
  it("is dealt with once its offer was closed: nothing asks about it again", async () => {
    vi.useFakeTimers();
    const { pool } = await (STATES["the page stopped (4400)"]?.make() ?? typed(false));
    expect(pool.work().pages).toBe(1);
    const [offer] = board.offers();
    expect(offer).toMatchObject({ why: "invalid" });
    board.closeOffer(offer?.id ?? 0);
    expect(pool.work().pages).toBe(0);
  });

  it("is not dealt with by closing an offer while the page still sends", async () => {
    vi.useFakeTimers();
    const { pool } = await (STATES["refused, the page going on"]?.make() ?? typed(false));
    board.closeOffer(board.offers()[0]?.id ?? 0);
    expect(board.offers()).toEqual([]);
    expect(pool.work().pages).toBe(1);
  });
});
