import { afterEach, expect, it, vi } from "vitest";

import { fakeLocks } from "@/test/locks";

import { type Tab, World, type Written } from "./testing/world";

// Every tab of this test loads the code anew. What draws is none of its business.
vi.mock("@/editor", () => ({ holdWork: () => undefined }));
vi.mock("@/ui", () => ({ showToast: () => "" }));

afterEach(() => vi.resetModules());

/** What can happen, each as often as it is here. The server answers more often than anything else is done. */
const events: readonly [often: number, happens: (world: World, tab: Tab) => unknown][] = [
  [6, (world, tab) => world.press(tab)],
  [3, (world, tab) => world.paste(tab)],
  [10, (world, tab) => world.type(tab)],
  [10, (world, tab) => world.end(tab)],
  [1, (world, tab) => world.look(tab)],
  [5, (world, tab) => world.decide(tab)],
  [3, (world) => world.others()],
  [2, (_, tab) => tab.die()],
  [3, (_, tab) => tab.leave()],
  [2, (world) => world.open()],
  [18, (world) => world.answer()],
];
const each = events.flatMap(([often, happens]) => Array.from({ length: often }, () => happens));

async function step(world: World): Promise<void> {
  const alive = world.tabs.filter(({ isAlive }) => isAlive);
  const tab = alive.length === 0 ? await world.open() : world.pick(alive);
  // Whoever is at another screen comes back, or the server answers meanwhile.
  if (tab.isHere) await world.pick(each)(world, tab);
  else if (world.next() < 0.5) tab.come();
  else world.answer();
  await world.rest();
}

const said = (all: readonly Written[]) => all.map(({ cell, what }) => [cell, what.slice(0, 12)]);
/** Many more of them: `VITE_ROUNDS=3000`, and then others with `VITE_FROM=3000`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 150);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);

it.each(Array.from({ length: rounds }, (_, n) => from + n))(
  "nothing that somebody writes vanishes without a word (%i)",
  async (seed) => {
    fakeLocks();
    const world = new World(seed);
    for (let n = 0; n < 60; n += 1) {
      await step(world);
      expect(said(world.hidden()), `after step ${n}`).toEqual([]);
    }
    expect(said(await world.missing())).toEqual([]);
  },
);
