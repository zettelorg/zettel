import { describe, expect, it } from "vitest";

import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS, type Lists, type SwitcherModel } from "./model";
import { budget, lists, pie, plan, setUp, visit } from "./model-testing";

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
