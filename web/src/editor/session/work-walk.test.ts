import { afterEach, describe, expect, it, vi } from "vitest";

import { sessionOver } from "@/lib/session-end";

import { board } from "./board";
import { isKept } from "./given-up";
import type { Pool } from "./pool";
import type { FakeSite } from "./testing/fake-site";
import { openPool, page, typeInto, W } from "./testing/pool";

/**
 * Many ways through what can happen to an open page, taken at random: after every step, each word
 * that was typed is stored, or in a document that still sends, or in an offer that is open, and the
 * browser asks before the tab goes. A seed names a walk, so one that fails can be taken again.
 */

const P = page(1);
const WALKS = 300;
const STEPS = 14;

/** Numbers that look random and are the same for the same seed. */
function random(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

interface World {
  site: FakeSite;
  pool: Pool;
  /** Every word that was typed. */
  words: string[];
}

const sessionOf = ({ pool }: World) => {
  const session = pool.get(P);
  if (session === null) throw new Error("The page was closed");
  return session;
};

/** What can happen, each by a name that a failing walk is told by. */
const STEPS_BY_NAME: Record<string, (world: World) => void | Promise<void>> = {
  type: (world) => {
    const session = sessionOf(world);
    const { typing, body } = session.view;
    if (typing === "closed" || body === null) return;
    // Three of a letter that no other word has: however the editor tells the change, they stay together.
    const word = String.fromCharCode(65 + world.words.length).repeat(3);
    world.words.push(word);
    typeInto(session, word);
  },
  "the connection breaks": ({ site }) => site.server(P).closeAll(1006),
  "the server restarts": ({ site }) => site.server(P).closeAll(1012),
  "the page starts over": ({ site }) => site.server(P).startOver(),
  "the client id is taken": ({ site }) => site.server(P).closeAll(4409),
  "the session ends": ({ site }) => site.server(P).closeAll(4401),
  "the app hears that the session is over": () => sessionOver.set(true),
  "the same person signs in again": ({ pool }) => {
    sessionOver.set(false);
    pool.resume();
  },
  "the page stops": ({ site }) => site.server(P).closeAll(4400),
  "the page is gone": ({ site }) => site.server(P).closeAll(4404),
  "the page is too large for this server": ({ site }) => site.server(P).closeAll(4507),
  "there is no room": ({ site }) => site.server(P).closeAll(4429),
  "the network is back": (world) => sessionOf(world).wake(),
  "the server stops answering": ({ site }) => {
    site.server(P).isAnswering = false;
  },
  "the server answers": ({ site }) => site.server(P).answer(),
  "the server stores no more": ({ site }) => {
    site.server(P).autosave = false;
  },
  "the server stores again": ({ site }) => {
    site.server(P).autosave = true;
    site.server(P).save();
  },
  "a moment passes": async () => {
    await vi.advanceTimersByTimeAsync(300);
  },
  "a second passes": async () => {
    await vi.advanceTimersByTimeAsync(1100);
  },
  "somebody is about to be asked to sign in": ({ pool }) => {
    void pool.beforeSignIn();
  },
  "the person puts an offer away whose words are still in their document": (world) => {
    // Not of a page that has stopped: that says that the words are dealt with.
    if (sessionOf(world).view.phase.is === "stopped") return;
    for (const offer of board.offers()) if (!isKept(offer)) board.closeOffer(offer.id);
  },
};

const NAMES = Object.keys(STEPS_BY_NAME);

/** The words that are neither stored, nor in a document that still sends, nor on offer. */
function lost(world: World): string[] {
  const session = sessionOf(world);
  const stored = world.site.server(P).text().join("\n");
  const offered = board
    .offers()
    .map(({ text }) => text)
    .join("\n");
  const sends = session.view.phase.is !== "stopped";
  const held = [session.late.unsent?.text ?? "", sends ? (session.unsent?.text ?? "") : ""].join(
    "\n",
  );
  return world.words.filter(
    (word) => !stored.includes(word) && !offered.includes(word) && !held.includes(word),
  );
}

/** Whether the browser asks before the tab goes. */
function asks(): boolean {
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return leaving.defaultPrevented;
}

async function walk(seed: number): Promise<string | null> {
  const next = random(seed);
  const { site, pool } = openPool();
  const world: World = { site, pool, words: [] };
  pool.hold(W, P);
  await site.quiet(false);
  const taken: string[] = [];
  for (let step = 0; step < STEPS; step += 1) {
    const name = NAMES[Math.floor(next() * NAMES.length)] ?? "type";
    taken.push(name);
    await STEPS_BY_NAME[name]?.(world);
    await site.quiet(false);
    const missing = lost(world);
    const stored = site.server(P).text().join("\n");
    const unstored = world.words.filter((word) => !stored.includes(word));
    const told = `seed ${seed}: ${taken.join(", ")}`;
    if (missing.length > 0) return `${told}: lost ${missing.join(",")}`;
    if (unstored.length > 0 && !asks()) return `${told}: nobody asks about ${unstored.join(",")}`;
  }
  pool.destroy();
  board.erase();
  sessionOver.set(false);
  return null;
}

afterEach(() => {
  sessionOver.set(false);
  vi.useRealTimers();
});

describe("whatever happens to a page, in whatever order", () => {
  it("no word that was typed is lost without a question", async () => {
    vi.useFakeTimers();
    const failed: string[] = [];
    for (let seed = 1; seed <= WALKS; seed += 1) {
      const fault = await walk(seed);
      if (fault !== null) failed.push(fault);
      sessionOver.set(false);
    }
    expect(failed).toEqual([]);
  });
});
