import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import { budget, lists, nearSource, setUp, textSource } from "./model-testing";
import { NEAR_AFTER_MS } from "./near";

const leave = aNode(6, { title: "Annual leave" });
const doctor = aNode(8, { title: "Doctors" });
const like = (page: typeof leave) =>
  aHit(page, { reason: { why: "by_meaning" }, certainty: "guessed" });

/** Every change of who may open what takes the similar pages away until they are asked for again. */
describe("the place of somebody who has gone down to a similar page", () => {
  function gone() {
    const texts = textSource();
    const near = nearSource();
    const all = setUp(lists(), texts.source, near.source);
    const { model } = all;
    const opened: string[] = [];
    model.onChosen((row) => opened.push(row.key));
    model.type("budget");
    all.answer("budget", budget);
    texts.found([], { meaning: "not_asked" });
    all.pass(NEAR_AFTER_MS);
    near.found([like(leave), like(doctor)]);
    model.select(leave.id);
    const selected = () => model.view().selected;
    expect(selected()).toBe(leave.id);
    near.takenAway();
    return { ...all, near, opened, selected };
  }

  it("is no other row meanwhile, and the same page once it is back", () => {
    const { near, selected, keys } = gone();
    expect(keys()).toEqual(["pages:01"]);
    expect(selected()).toBeNull();
    near.found([like(doctor), like(leave)]);
    expect(selected()).toBe(leave.id);
  });

  it("outlasts one change after the other", () => {
    const { near, selected } = gone();
    near.takenAway();
    near.takenAway();
    expect(selected()).toBeNull();
    near.found([like(leave)]);
    expect(selected()).toBe(leave.id);
  });

  it("is where the keys go that are pressed meanwhile", () => {
    const { model, near, opened } = gone();
    model.move(1);
    model.enter("here");
    expect(opened).toEqual([]);
    near.found([like(leave), like(doctor)]);
    expect(opened).toEqual([doctor.id]);
  });

  it.each(["the page does not come back", "the server does not answer"])(
    "is lost when %s, and an Enter that was meant for it opens no other page",
    (why) => {
      const { model, near, opened, selected } = gone();
      model.enter("here");
      if (why === "the server does not answer") near.fail();
      else near.found([like(doctor)]);
      expect(opened).toEqual([]);
      expect(selected()).toBe(budget.id);
    },
  );

  it("is given up by whoever points at another row, or types on", () => {
    const pointed = gone();
    pointed.model.select(budget.id);
    pointed.near.found([like(leave)]);
    expect(pointed.selected()).toBe(budget.id);

    const typed = gone();
    typed.model.type("budge");
    typed.answer("budge", budget);
    expect(typed.selected()).toBe(budget.id);
  });
});
