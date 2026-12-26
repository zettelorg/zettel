import { vi } from "vitest";

import type { Favorite, PageId, PageNode, RecentPage } from "@/api/types";
import { buildTree } from "@/features/tree";
import type { IndexState, TitleHit } from "@/lib/title-index";
import { testId, testTime } from "@/test/ids";
import { aNode, aSpace, testPosition } from "@/test/pages";

import { effects, foundBy, type Action, type ActionId } from "./actions";
import { SwitcherModel, type Clock, type Lists } from "./model";

/** What the tests of the switcher's model share: three pages, and a model with a clock to turn. */

const me = testId("UserId", 1);
export const budget = aNode(1, { title: "Budget" });
export const plan = aNode(2, { title: "Budget plan" });
export const pie = aNode(3, { title: "Apple pie" });
const all = [budget, plan, pie];

export const visit = (page: PageNode): RecentPage => ({
  page_id: page.id,
  visited_at: testTime("2026-12-25T09:00:00Z"),
  score_milli: 1000,
});
export const favourite = (page: PageNode): Favorite => ({
  page_id: page.id,
  position: testPosition("a0"),
});
/** One of the fixed actions as the app makes it, with a label of the test's and nothing to run. */
export const fixed = (id: ActionId, label: string, run: () => void = () => undefined): Action => ({
  id,
  label,
  words: foundBy(id, label),
  effect: effects[id],
  run,
});
const actions: Action[] = [fixed("new_page", "New page in Private"), fixed("theme", "Dark theme")];

export function lists(changes: Partial<Lists> = {}, pages: readonly PageNode[] = all): Lists {
  return {
    sources: { tree: buildTree(pages), spaces: [aSpace(1, { name: "Home" })], me },
    recent: [],
    favourites: [],
    actions,
    offers: [],
    onScreen: null,
    complete: true,
    ...changes,
  };
}

/** A clock the test turns, and an index whose answers the test gives. */
export function setUp(first: Lists = lists()) {
  let now = 1000;
  const timers = new Set<{ at: number; run: () => void }>();
  const clock: Clock = {
    now: () => now,
    after: (ms, run) => {
      const timer = { at: now + ms, run };
      timers.add(timer);
      return () => timers.delete(timer);
    },
  };
  const pass = (ms: number) => {
    now += ms;
    for (const timer of [...timers]) {
      if (timer.at > now) continue;
      timers.delete(timer);
      timer.run();
    }
  };
  let state: IndexState<PageId> = { status: "ready", answer: null, titles: 3 };
  const listeners = new Set<() => void>();
  const titles = {
    ask: vi.fn<(text: string) => void>(),
    state: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  const say = (change: Partial<IndexState<PageId>>) => {
    state = { ...state, ...change };
    for (const listener of listeners) listener();
  };
  const answer = (text: string, ...pages: PageNode[]) => {
    const hits: TitleHit<PageId>[] = pages.map(({ id }) => ({ id, marks: [0, 3] }));
    say({ answer: { text, hits } });
  };
  const model = new SwitcherModel(titles, clock);
  model.connect();
  model.setLists(first);
  const keys = () => model.view().rows.map((row) => `${row.group}:${row.key.slice(-2)}`);
  return { model, titles, say, answer, pass, keys };
}
