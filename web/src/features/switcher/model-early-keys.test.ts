import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import type { Lists } from "./model";
import { budget, lists, pie, plan, setUp, textSource, visit } from "./model-testing";

/**
 * Arrow keys that are pressed before the rows for what was typed are there. The rows on screen are
 * those of an earlier text until then, and can look just the same: nobody sees that they are to wait.
 */
describe("an arrow key that comes before the rows", () => {
  const shelves = Array.from({ length: 20 }, (_, at) =>
    aNode(at + 10, { title: `Shelf ${String(at + 1)}` }),
  );

  function early(first: Lists = lists()) {
    const texts = textSource();
    const made = setUp(first, texts.source);
    const opened: string[] = [];
    made.model.onChosen((row, target) => opened.push(`${row.key.slice(-2)} ${target}`));
    const selected = () => made.model.view().selected;
    return { ...made, texts, opened, selected };
  }

  it("counts like one that comes after them, where the rows look the same before and after", () => {
    const { model, answer, selected } = early(lists({}, shelves));
    const keys = () => model.view().rows.map(({ key }) => key);
    model.type("shel");
    answer("shel", ...shelves);
    const before = keys();
    expect(before).toHaveLength(6);
    model.type("shelf");
    // What somebody sees is complete, and is the answer to the key before.
    expect(keys()).toEqual(before);
    model.move(1);
    expect(selected()).toBeNull();
    answer("shelf", ...shelves);
    expect(keys()).toEqual(before);
    for (let step = 2; step <= 5; step += 1) model.move(1);
    expect(selected()).toBe("more:pages");
  });

  it("stays where it led when the server answers later", () => {
    const { model, answer, texts, selected } = early();
    model.type("bud");
    model.move(1);
    answer("bud", budget, plan);
    expect(selected()).toBe(plan.id);
    texts.found([aHit(pie)]);
    expect(selected()).toBe(plan.id);
  });

  it("waits for the server where no title was found", () => {
    const { model, answer, texts, selected } = early();
    model.type("soup");
    answer("soup");
    model.move(1);
    expect(selected()).toBeNull();
    texts.found([aHit(budget), aHit(pie)]);
    expect(selected()).toBe(pie.id);
  });

  it("waits for the pages of the workspace, when nothing is typed yet", () => {
    const { model, selected } = early(lists({ sources: null }));
    model.move(1);
    model.setLists(lists({ recent: [visit(pie), visit(budget)] }));
    expect(selected()).toBe(budget.id);
  });

  it("is followed by an Enter, which opens the row that it led to", () => {
    const { model, answer, opened } = early();
    model.type("bud");
    model.move(1);
    model.enter("here");
    answer("bud", budget, plan);
    expect(opened).toEqual(["02 here"]);
  });

  it("leads no Enter to an action that changes something: nobody has seen it", () => {
    const { model, answer, texts, opened, selected } = early();
    model.type("new page");
    model.move(1);
    model.enter("here");
    answer("new page");
    texts.found([]);
    const [row] = model.view().rows;
    expect(row).toMatchObject({ kind: "action", action: { id: "new_page" } });
    expect(selected()).toBe(row?.key);
    expect(opened).toEqual([]);
    // Now it is there to be seen.
    model.enter("here");
    expect(opened).toHaveLength(1);
  });

  it("is forgotten with the next key, when nothing is found, and when the switcher is closed", () => {
    const { model, answer, texts, selected } = early();
    model.type("bud");
    model.move(1);
    model.type("budg");
    answer("budg", budget, plan);
    expect(selected()).toBe(budget.id);

    model.type("budx");
    model.move(1);
    answer("budx");
    texts.found([]);
    answer("budx", budget, plan);
    expect(selected()).toBe(budget.id);

    model.type("bud");
    model.move(1);
    model.close();
    model.setLists(lists({ recent: [visit(pie), visit(budget)] }));
    expect(selected()).toBe(pie.id);
  });
});
