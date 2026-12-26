import { describe, expect, it } from "vitest";

import type { Offer } from "./actions";
import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS } from "./model";
import { budget, lists, setUp } from "./model-testing";

/** Somebody who may write, with a page open that they may edit. */
function writer() {
  const made: string[] = [];
  const offers: Offer[] = [
    { id: "new_named_here", place: "“Kitchen”", make: (title) => made.push(`here: ${title}`) },
    { id: "new_named", place: "Private", make: (title) => made.push(`home: ${title}`) },
  ];
  const set = setUp(lists({ offers }));
  set.model.onChosen((row) => {
    if (row.kind === "action") row.action.run();
  });
  const labels = () =>
    set.model.view().rows.flatMap((row) => (row.kind === "action" ? [row.action.label] : []));
  return { ...set, made, labels };
}

describe("making a page of what was typed", () => {
  it("is offered last, after what was found: where one is first, then where one keeps one's own", () => {
    const { model, answer, keys, labels } = writer();
    model.type("new budget");
    answer("new budget", budget);
    expect(keys()).toEqual(["pages:01", "actions:re", "actions:ed"]);
    expect(labels()).toEqual([
      "New page “new budget” in “Kitchen”",
      "New page “new budget” in Private",
    ]);
    expect(model.view().selected).toBe(budget.id);
  });

  it("is no find: a text that finds nothing else still keeps the last rows dimmed first", () => {
    const { model, answer, pass, keys } = writer();
    model.type("bud");
    answer("bud", budget);
    model.type("budx");
    answer("budx");
    expect(keys()).toEqual(["pages:01", "actions:re", "actions:ed"]);
    expect(model.view()).toMatchObject({ dimmed: true, selected: null });
    pass(REST_MS);
    expect(keys()).toEqual(["actions:re", "actions:ed"]);
    expect(model.view()).toMatchObject({ dimmed: false, note: "nothing" });
  });

  it("is never selected by itself, and Enter makes nothing, however often it is pressed", () => {
    const { model, answer, pass, made } = writer();
    model.type("tile samplez");
    answer("tile samplez");
    model.enter("here");
    pass(REST_MS);
    expect(model.view().selected).toBeNull();
    model.enter("here");
    model.enter("here");
    expect(made).toEqual([]);
  });

  it("takes an arrow key first: down for the first offer, up for the last", () => {
    const { model, answer, pass, made } = writer();
    model.type("  Budget 2027 ");
    answer("Budget 2027");
    pass(REST_MS);
    model.move(1);
    expect(model.view().selected).toBe("action:new_named_here");
    model.enter("here");
    model.type("Budget 2028");
    answer("Budget 2028");
    pass(REST_MS);
    model.move(-1);
    expect(model.view().selected).toBe("action:new_named");
    model.enter("here");
    expect(made).toEqual(["here: Budget 2027", "home: Budget 2028"]);
  });

  it("or the pointer", () => {
    const { model, answer, pass, made } = writer();
    model.type("Budget 2027");
    answer("Budget 2027");
    pass(REST_MS);
    model.select("action:new_named");
    model.enter("here");
    expect(made).toEqual(["home: Budget 2027"]);
  });

  it("stays selected when something else changes", () => {
    const { model, answer, pass, say } = writer();
    model.type("Budget 2027");
    answer("Budget 2027");
    pass(REST_MS);
    model.move(1);
    say({ titles: 4 });
    expect(model.view().selected).toBe("action:new_named_here");
  });

  it("is not made by Enter when titles cannot be searched, although a page of that name may exist", () => {
    const { model, say, made } = writer();
    say({ status: "unavailable" });
    model.type("tile samples");
    expect(model.view()).toMatchObject({ note: "unavailable", selected: null });
    model.enter("here");
    expect(made).toEqual([]);
  });

  it("nor by an Enter that waited for titles which then could not be read", () => {
    const { model, say, made } = writer();
    say({ status: "loading" });
    model.type("tile samples");
    model.enter("here");
    say({ status: "unavailable" });
    expect(model.view().selected).toBeNull();
    expect(made).toEqual([]);
  });

  it("leaves Enter to an action that the words match", () => {
    const { model, say, labels } = writer();
    say({ status: "unavailable" });
    model.type("dark");
    expect(labels()[0]).toBe("Dark theme");
    expect(model.view().selected).toBe("action:theme");
  });

  it("is not offered after a >, nor before anything is typed", () => {
    const { model, keys } = writer();
    expect(keys()).toEqual([]);
    model.type("> dark");
    expect(keys()).toEqual(["actions:me"]);
  });

  it("is said to a screen reader, which hears of no selected row", () => {
    const { model, answer, pass } = writer();
    model.type("zzz");
    answer("zzz");
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe(
      "Nothing found. Arrow down for: New page “zzz” in “Kitchen”",
    );
  });
});
