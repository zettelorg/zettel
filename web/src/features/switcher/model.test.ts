import { describe, expect, it, vi } from "vitest";

import type { Favorite, PageId, PageNode, RecentPage } from "@/api/types";
import { buildTree } from "@/features/tree";
import type { IndexState, TitleHit } from "@/lib/title-index";
import { testId, testTime } from "@/test/ids";
import { aNode, aSpace, testPosition } from "@/test/pages";

import { otherWords, type Action } from "./actions";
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
  { id: "new_page", label: "New page", words: otherWords.new_page, run: () => undefined },
  { id: "theme", label: "Dark theme", words: otherWords.theme, run: () => undefined },
];

function lists(changes: Partial<Lists> = {}, pages: readonly PageNode[] = all): Lists {
  return {
    sources: { tree: buildTree(pages), spaces: [aSpace(1, { name: "Home" })], me },
    recent: [],
    favourites: [],
    actions,
    makeNamed: null,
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

describe("which row is selected", () => {
  const sel = (model: SwitcherModel) => model.view().selected?.slice(-2) ?? null;

  it("is the first row when the switcher is opened", () => {
    const { model } = setUp(lists({ recent: [visit(pie), visit(budget)] }));
    expect(sel(model)).toBe("03");
  });

  it("stays on its page when the lists change without a key, although nobody moved it", () => {
    // As after a start from the saved copy: the server's list of recent pages arrives later.
    const { model } = setUp(lists({ recent: [visit(pie), visit(budget)] }));
    model.setLists(lists({ recent: [visit(plan), visit(pie), visit(budget)] }));
    expect(sel(model)).toBe("03");
  });

  it("stays on its page when somebody renames another one and the index answers anew", () => {
    const { model, answer } = setUp();
    model.type("bud");
    answer("bud", budget, plan);
    expect(sel(model)).toBe("01");
    // The same text, another answer: a page that now matches better comes first.
    answer("bud", pie, budget, plan);
    expect(sel(model)).toBe("01");
  });

  it("goes to the first row with every key, once the answer to that key is there", () => {
    const { model, answer } = setUp();
    model.type("bud");
    answer("bud", budget, plan);
    model.move(1);
    expect(sel(model)).toBe("02");
    model.type("budg");
    // The rows on screen are still those of "bud": none of them is selected.
    expect(sel(model)).toBeNull();
    answer("budg", plan, budget);
    expect(sel(model)).toBe("02");
    model.move(1);
    model.type("budge");
    answer("budge", plan, budget);
    expect(sel(model)).toBe("02");
  });

  it("goes to the first row only when its own page is gone", () => {
    const { model, answer } = setUp();
    model.type("bud");
    answer("bud", budget, plan);
    model.move(1);
    model.setLists(lists({}, [budget, pie]));
    expect(sel(model)).toBe("01");
  });

  it.each([
    [1, "02"],
    [2, "03"],
    [3, "03"],
    [-1, "03"],
    [50, "03"],
    [-50, "01"],
  ])("moves by %i to %s, around the ends by one step and up to them by more", (by, to) => {
    const { model, answer } = setUp();
    model.type("p");
    answer("p", budget, plan, pie);
    model.move(by);
    expect(sel(model)).toBe(to);
  });

  it("follows the pointer", () => {
    const { model, answer } = setUp();
    model.type("bud");
    answer("bud", budget, plan);
    model.select(plan.id);
    expect(sel(model)).toBe("02");
  });

  it("is nothing while the rows are dimmed, whatever is pressed", () => {
    const { model, answer } = setUp();
    model.type("bud");
    answer("bud", budget, plan);
    model.type("budx");
    answer("budx");
    expect(sel(model)).toBeNull();
    model.move(1);
    model.select(plan.id);
    expect(sel(model)).toBeNull();
  });
});

describe("Enter", () => {
  function chosen(first: Lists = lists()) {
    const made = setUp(first);
    const opened: string[] = [];
    made.model.onChosen((row, target) => opened.push(`${row.key.slice(-2)} ${target}`));
    return { ...made, opened };
  }

  it("opens the selected row", () => {
    const { model, answer, opened } = chosen();
    model.type("bud");
    answer("bud", budget, plan);
    model.move(1);
    model.enter("here");
    model.enter("new_tab");
    expect(opened).toEqual(["02 here", "02 new_tab"]);
  });

  it("waits for the answer to what was typed, and never opens a row of an earlier text", () => {
    // As with a slow matcher: the recent pages are still listed when Enter is pressed.
    const { model, answer, opened } = chosen(lists({ recent: [visit(pie)] }));
    model.type("bud");
    model.enter("here");
    expect(opened).toEqual([]);
    expect(model.view().pending).toBe(true);
    answer("bu", pie);
    expect(opened).toEqual([]);
    answer("bud", plan, budget);
    expect(opened).toEqual(["02 here"]);
  });

  it("opens the best match for a text and an Enter that come in one burst", () => {
    const { model, answer, opened } = chosen();
    model.type("b");
    model.type("bu");
    model.type("bud");
    model.enter("new_tab");
    answer("b", pie);
    answer("bu", pie);
    answer("bud", budget);
    expect(opened).toEqual(["01 new_tab"]);
  });

  it("is forgotten when the person types on, or closes", () => {
    const { model, answer, opened } = chosen();
    model.type("bud");
    model.enter("here");
    model.type("budg");
    answer("budg", budget);
    model.type("b");
    model.enter("here");
    model.close();
    answer("b", budget);
    expect(opened).toEqual([]);
  });

  it("opens nothing when the answer finds nothing, and nothing on dimmed rows", () => {
    const { model, answer, opened } = chosen();
    model.type("bud");
    answer("bud", budget);
    model.type("budx");
    model.enter("here");
    answer("budx");
    model.enter("here");
    model.enter("new_tab");
    expect(opened).toEqual([]);
  });

  it("opens the first recent page at once when nothing is typed", () => {
    const { model, opened } = chosen(lists({ recent: [visit(pie), visit(budget)] }));
    model.enter("here");
    expect(opened).toEqual(["03 here"]);
  });

  it("waits while the titles are still being read", () => {
    const { model, say, answer, opened } = chosen();
    say({ status: "loading" });
    model.type("bud");
    model.enter("here");
    say({ status: "ready" });
    expect(opened).toEqual([]);
    answer("bud", budget);
    expect(opened).toEqual(["01 here"]);
  });
});

describe("making a page of what was typed", () => {
  function writer() {
    const made: string[] = [];
    const set = setUp(lists({ makeNamed: (title) => made.push(title) }));
    const opened: string[] = [];
    set.model.onChosen((row) => {
      opened.push(row.key);
      if (row.kind === "action") row.action.run();
    });
    return { ...set, made, opened };
  }

  it("is the last entry, after the pages and the actions that were found", () => {
    const { model, answer, keys } = writer();
    model.type("new budget");
    answer("new budget", budget);
    expect(keys()).toEqual(["pages:01", "actions:ed"]);
    expect(model.view().selected).toBe(budget.id);
    expect(model.view().rows.at(-1)).toMatchObject({
      kind: "action",
      action: { label: "New page “new budget”" },
    });
  });

  it("is no find: a text that finds nothing else still keeps the last rows dimmed first", () => {
    const { model, answer, pass, keys } = writer();
    model.type("bud");
    answer("bud", budget);
    model.type("budx");
    answer("budx");
    expect(keys()).toEqual(["pages:01", "actions:ed"]);
    expect(model.view()).toMatchObject({ dimmed: true, selected: null });
    // Once the typing has rested it is what is left, and Enter makes the page.
    pass(REST_MS);
    expect(keys()).toEqual(["actions:ed"]);
    expect(model.view()).toMatchObject({
      dimmed: false,
      note: "nothing",
      selected: "action:new_named",
    });
    model.enter("here");
  });

  it("makes the page with the title as it was typed", () => {
    const { model, answer, pass, made } = writer();
    model.type("  Budget 2027 ");
    answer("Budget 2027");
    pass(REST_MS);
    model.enter("here");
    expect(made).toEqual(["Budget 2027"]);
  });

  it("is not offered after a >, nor before anything is typed", () => {
    const { model, keys } = writer();
    expect(keys()).toEqual([]);
    model.type("> dark");
    expect(keys()).toEqual(["actions:me"]);
  });
});

describe("what a screen reader is told while the titles are still read", () => {
  it("is nothing, and then what was found", () => {
    const { model, say, answer, pass } = setUp();
    say({ status: "loading" });
    model.type("bud");
    pass(ANNOUNCE_MS);
    // Not "nothing found": nothing is known yet.
    expect(model.view().announcement).toBe("");
    say({ status: "ready" });
    answer("bud", budget, plan);
    expect(model.view().announcement).toBe("2 pages");
  });

  it("is said again when the rows change under the same text", () => {
    const { model, answer, pass } = setUp();
    model.type("bud");
    answer("bud");
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("Nothing found");
    answer("bud", budget);
    expect(model.view().announcement).toBe("1 page");
  });
});
