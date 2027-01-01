import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import { budget, lists, moreFollow, nearSource, pie, setUp, textSource } from "./model-testing";
import { NEAR_AFTER_MS } from "./near";
import { described } from "./rows";

const leave = aNode(6, { title: "Annual leave" });
const minutes = aNode(7, { title: "Minutes of May" });
const doctor = aNode(8, { title: "Doctors" });
const like = (page: typeof leave) =>
  aHit(page, { reason: { why: "by_meaning" }, certainty: "guessed" });

/** A list for `text`, for which the server has found `hits` by their words. */
function typed(text: string, hits: Parameters<ReturnType<typeof textSource>["found"]>) {
  const texts = textSource();
  const near = nearSource();
  const all = setUp(lists(), texts.source, near.source);
  all.model.type(text);
  all.answer(text, ...(text === "budget" ? [budget] : []));
  texts.found(...hits);
  return { ...all, texts, near };
}

const ready = { meaning: "not_asked" } as const;

describe("pages that say the same in other words", () => {
  it("are asked for once the typing has rested, and stand below everything else", () => {
    const { model, near, pass, drawn } = typed("budget", [[aHit(minutes)], ready]);
    pass(NEAR_AFTER_MS - 1);
    expect(near.questions).toEqual([]);
    pass(1);
    expect(near.questions).toEqual(["budget"]);
    const before = drawn();
    const { selected } = model.view();
    near.found([like(leave), like(minutes), like(budget), like(doctor)]);
    // Whoever is listed above is not listed again.
    expect(drawn()).toEqual([...before, "near:06", "near:08"]);
    expect(model.view().selected).toBe(selected);
    expect(described(model.view().rows)).toBe("2 pages, 2 similar pages");
    expect(model.view().announcement).toBe("2 pages, 2 similar pages");
  });

  it("wait for the answer about the words, however long that takes", () => {
    const texts = textSource();
    const near = nearSource();
    const { model, answer, pass } = setUp(lists(), texts.source, near.source);
    model.type("budget");
    answer("budget", budget);
    pass(NEAR_AFTER_MS * 5);
    expect(near.questions).toEqual([]);
    texts.found([aHit(minutes)], ready);
    expect(near.questions).toEqual(["budget"]);
  });

  it("are not asked for where the words are to be found exactly", () => {
    const { near, pass } = typed("budget", [[], { meaning: "never" }]);
    pass(NEAR_AFTER_MS);
    expect(near.questions).toEqual([]);
  });

  it("are not asked for where the server does not know them, nor by whoever closes the list", () => {
    const { near, pass } = typed("budget", [[], { meaning: "off" }]);
    pass(NEAR_AFTER_MS);
    expect(near.questions).toEqual([]);
    const closed = typed("budget", [[], ready]);
    closed.model.close();
    closed.pass(NEAR_AFTER_MS);
    expect(closed.near.questions).toEqual([]);
  });

  it("are gone with the next letter, and the ones for the new text come later", () => {
    const { model, near, texts, answer, pass, drawn } = typed("budget", [[], ready]);
    pass(NEAR_AFTER_MS);
    near.found([like(leave)]);
    expect(drawn()).toContain("near:06");
    model.type("budget p");
    answer("budget p", budget);
    texts.found([], ready);
    expect(drawn()).not.toContain("near:06");
    pass(NEAR_AFTER_MS);
    expect(near.questions).toEqual(["budget", "budget p"]);
  });

  it("are there where no page has the words, and Enter opens none by itself", () => {
    const { model, near, pass, drawn } = typed("sick calls", [[], ready]);
    const chosen: string[] = [];
    model.onChosen((row) => chosen.push(row.key));
    pass(NEAR_AFTER_MS);
    expect(model.view().lines).toContain("Nothing found for “sick calls”.");
    near.found([like(leave)]);
    expect(drawn()).toEqual(["near:06"]);
    expect(model.view().lines).toEqual(["No page has the words “sick calls”."]);
    expect(model.view().announcement).toMatch(/^1 similar page/);
    model.enter("here");
    expect(chosen).toEqual([]);
    model.move(1);
    model.enter("here");
    expect(chosen).toEqual([leave.id]);
  });

  it("keep the selection while the list is made anew", () => {
    const { model, near, pass, drawn } = typed("sick calls", [[], ready]);
    model.setLists(lists({}, [budget, leave]));
    pass(NEAR_AFTER_MS);
    near.found([like(leave), like(doctor)]);
    model.move(1);
    model.setLists(lists({ complete: false }, [budget, leave]));
    expect(model.view().selected).toBe(leave.id);
    expect(drawn()).toEqual(["near:06", "near:08"]);
  });

  it("leave the list when their page is taken from the reader", () => {
    const { model, near, texts, answer, pass, drawn } = typed("budget", [[aHit(leave)], ready]);
    model.setLists(lists({}, [budget, leave]));
    model.type("sick calls");
    answer("sick calls");
    texts.found([], ready);
    pass(NEAR_AFTER_MS);
    near.found([like(leave), like(doctor)]);
    expect(drawn()).toEqual(["near:06", "near:08"]);
    model.setLists(lists({}, [budget]));
    expect(drawn()).toEqual(["near:08"]);
  });

  it("stay below the rows that somebody asks for", () => {
    const { model, near, texts, pass, drawn } = typed("budget", [
      [aHit(minutes)],
      { ...ready, next: moreFollow() },
    ]);
    pass(NEAR_AFTER_MS);
    near.found([like(leave)]);
    model.more("more:text");
    texts.part([aHit(pie)]);
    expect(drawn().at(-1)).toBe("near:06");
    expect(near.questions).toEqual(["budget"]);
  });

  it("may be missing while the server still reads, which a line says", () => {
    const { model, near, pass } = typed("budget", [[], ready]);
    pass(NEAR_AFTER_MS);
    near.found([], "building");
    expect(model.view().lines).toEqual([
      "The server is still learning what pages mean: similar ones may be missing.",
    ]);
  });
});
