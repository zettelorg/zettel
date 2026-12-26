import { describe, expect, it, vi } from "vitest";

import type { Favorite, PageId, PageNode, RecentPage } from "@/api/types";
import { buildTree } from "@/features/tree";
import type { IndexState, TitleHit } from "@/lib/title-index";
import { testId, testTime } from "@/test/ids";
import { aNode, aSpace, testPosition } from "@/test/pages";

import type { Action } from "./actions";
import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS, SwitcherModel, type Clock, type Lists } from "./model";

const me = testId("UserId", 1);
const budget = aNode(1, { title: "Budget" });
const plan = aNode(2, { title: "Budget plan" });
const pie = aNode(3, { title: "Apple pie" });
const all = [budget, plan, pie];

const visit = (page: PageNode): RecentPage => ({
  page_id: page.id,
  visited_at: testTime("2026-12-25T09:00:00Z"),
  score_milli: 1000,
});
const favourite = (page: PageNode): Favorite => ({
  page_id: page.id,
  position: testPosition("a0"),
});
const actions: Action[] = [
  { id: "new_page", label: "New page", run: () => undefined },
  { id: "theme", label: "Dark theme", run: () => undefined },
];

function lists(changes: Partial<Lists> = {}, pages: readonly PageNode[] = all): Lists {
  return {
    sources: { tree: buildTree(pages), spaces: [aSpace(1, { name: "Home" })], me },
    recent: [],
    favourites: [],
    actions,
    onScreen: null,
    complete: true,
    ...changes,
  };
}

/** A clock the test turns, and an index whose answers the test gives. */
function setUp(first: Lists = lists()) {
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

describe("before anything is typed", () => {
  it("lists the recent pages, then the favourites that are not among them, and asks nothing", () => {
    const { model, titles, keys } = setUp(
      lists({
        recent: [visit(pie), visit(budget)],
        favourites: [favourite(budget), favourite(plan)],
      }),
    );
    expect(keys()).toEqual(["recent:03", "recent:01", "favourites:02"]);
    expect(model.view()).toMatchObject({ dimmed: false, note: null, announcement: "" });
    expect(titles.ask).not.toHaveBeenCalled();
  });

  it("says what the list is for while it is empty", () => {
    expect(setUp().model.view()).toMatchObject({ rows: [], note: "empty" });
  });

  it("waits for the pages while they are not there yet", () => {
    expect(setUp(lists({ sources: null })).model.view()).toMatchObject({
      rows: [],
      note: "reading",
    });
  });

  it("follows the lists as they change", () => {
    const { model, keys } = setUp();
    model.setLists(lists({ recent: [visit(plan)] }));
    expect(keys()).toEqual(["recent:02"]);
  });
});

describe("typing", () => {
  it("asks the index for the words, and lists what it found in its order, then the actions", () => {
    const { model, titles, answer, keys } = setUp(lists({ recent: [visit(pie)] }));
    model.type(" new ");
    expect(titles.ask).toHaveBeenLastCalledWith("new");
    // Until the answer is there the list stays as it was: nothing is drawn twice for one key.
    expect(keys()).toEqual(["recent:03"]);
    answer("new", plan, budget);
    expect(keys()).toEqual(["pages:02", "pages:01", "actions:ge"]);
    expect(model.view().rows[0]).toMatchObject({ marks: [0, 3], path: ["Home"] });
  });

  it("does not take the answer to an earlier text for the answer to this one", () => {
    const { model, answer, keys } = setUp(lists({ recent: [visit(pie)] }));
    model.type("bud");
    model.type("budg");
    answer("bud", budget, plan);
    expect(keys()).toEqual(["recent:03"]);
    answer("budg", budget);
    expect(keys()).toEqual(["pages:01"]);
  });

  it("goes back to the recent pages when the box is emptied", () => {
    const { model, titles, answer, keys } = setUp(lists({ recent: [visit(pie)] }));
    model.type("bud");
    answer("bud", budget);
    model.type("");
    expect(titles.ask).toHaveBeenLastCalledWith("");
    expect(keys()).toEqual(["recent:03"]);
  });

  it("shows only actions after a >", () => {
    const { model, titles, keys } = setUp(lists({ recent: [visit(pie)] }));
    model.type(">");
    expect(keys()).toEqual(["actions:ge", "actions:me"]);
    model.type("> dark");
    expect(keys()).toEqual(["actions:me"]);
    expect(titles.ask).toHaveBeenLastCalledWith("");
  });
});

describe("a key that finds nothing", () => {
  function typedIntoNothing() {
    const made = setUp();
    made.model.type("bud");
    made.answer("bud", budget, plan);
    made.pass(100);
    made.model.type("budx");
    made.answer("budx");
    return made;
  }

  it("keeps the last rows, dimmed", () => {
    const { model, keys } = typedIntoNothing();
    expect(keys()).toEqual(["pages:01", "pages:02"]);
    expect(model.view()).toMatchObject({ dimmed: true, note: null });
  });

  it("says that nothing was found once the typing has rested", () => {
    const { model, pass } = typedIntoNothing();
    pass(REST_MS - 1);
    expect(model.view()).toMatchObject({ dimmed: true, note: null });
    pass(1);
    expect(model.view()).toMatchObject({ rows: [], dimmed: false, note: "nothing" });
  });

  it("is over at once when typing on finds something", () => {
    const { model, answer, pass, keys } = typedIntoNothing();
    pass(REST_MS);
    model.type("bud");
    answer("bud", budget, plan);
    expect(keys()).toEqual(["pages:01", "pages:02"]);
    expect(model.view()).toMatchObject({ dimmed: false, note: null });
  });

  it("loses a page that is taken away while its row is dimmed", () => {
    const { model, keys } = typedIntoNothing();
    model.setLists(lists({}, [plan, pie]));
    expect(keys()).toEqual(["pages:02"]);
    expect(model.view().dimmed).toBe(true);
  });

  it("does not happen for words that only an action matches", () => {
    const { model, answer, keys } = setUp();
    model.type("dark");
    answer("dark");
    expect(keys()).toEqual(["actions:me"]);
    expect(model.view().dimmed).toBe(false);
  });
});

describe("a page that is taken away while the switcher is open", () => {
  it("leaves the list at once", () => {
    const { model, answer, keys } = setUp();
    model.type("bud");
    answer("bud", budget, plan);
    model.setLists(lists({}, [plan, pie]));
    expect(keys()).toEqual(["pages:02"]);
  });
});

describe("without the index of titles", () => {
  it("still lists recent pages and favourites, and says that titles cannot be searched", () => {
    const { model, say, keys } = setUp(lists({ recent: [visit(pie)] }));
    say({ status: "unavailable" });
    expect(keys()).toEqual(["recent:03"]);
    expect(model.view().note).toBeNull();
    model.type("new");
    expect(keys()).toEqual(["actions:ge"]);
    expect(model.view()).toMatchObject({ dimmed: false, note: "unavailable" });
  });

  it("says that it is still reading while the titles load, and answers when they are in", () => {
    const { model, say, answer, keys } = setUp();
    say({ status: "loading" });
    model.type("bud");
    expect(model.view()).toMatchObject({ rows: [], note: "reading" });
    say({ status: "ready" });
    answer("bud", budget);
    expect(keys()).toEqual(["pages:01"]);
    expect(model.view().note).toBeNull();
  });

  it("says when the workspace has more pages than it holds", () => {
    const { model, answer } = setUp(lists({ complete: false }));
    model.type("bud");
    answer("bud", budget);
    expect(model.view().note).toBe("incomplete");
  });
});

describe("what a screen reader is told", () => {
  it("is said once the typing has rested, and not for each key", () => {
    const { model, answer, pass } = setUp();
    model.type("n");
    answer("n", budget);
    model.type("ne");
    answer("ne", budget, plan);
    model.type("new");
    answer("new", budget, plan);
    expect(model.view().announcement).toBe("");
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("2 pages, 1 action");
  });

  it.each<[string, PageNode[], string]>([
    ["bud", [budget], "1 page"],
    ["dark", [], "1 action"],
    ["zzz", [], "Nothing found"],
  ])("for %o: %o", (text, found, said) => {
    const { model, answer, pass } = setUp();
    model.type(text);
    answer(text, ...found);
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe(said);
  });
});

describe("closing", () => {
  it("forgets the text, the dimming and what was asked", () => {
    const { model, titles, answer, pass, keys } = setUp(lists({ recent: [visit(pie)] }));
    model.type("zzz");
    answer("zzz");
    pass(REST_MS);
    model.close();
    expect(titles.ask).toHaveBeenLastCalledWith("");
    expect(model.view()).toMatchObject({ text: "", dimmed: false, note: null, announcement: "" });
    expect(keys()).toEqual(["recent:03"]);
  });

  it("tells whoever watches, and gives the same view until something changes", () => {
    const { model } = setUp();
    const heard = vi.fn();
    model.subscribe(heard);
    const before = model.view();
    expect(model.view()).toBe(before);
    model.type("b");
    expect(heard).toHaveBeenCalled();
    expect(model.view()).not.toBe(before);
  });
});
