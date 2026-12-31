import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import { budget, lists, moreFollow, setUp, textSource } from "./model-testing";

/**
 * The rows that ask for more. Choosing one changes the list under the selection, and the rule
 * holds there too: the selection moves by a key, the pointer, or the loss of its row, and by
 * nothing else.
 */

const hits = (from: number, count: number) =>
  Array.from({ length: count }, (_, at) => aHit(aNode(from + at, { title: `Hit ${from + at}` })));

function listing(count = 3) {
  const texts = textSource();
  const set = setUp(lists(), texts.source);
  const opened: string[] = [];
  set.model.onChosen((row) => {
    if (row.kind === "more") set.model.more(row.key);
    else opened.push(row.key.slice(-2));
  });
  set.model.type("hit");
  set.answer("hit");
  texts.found(hits(0x30, count), { next: moreFollow() });
  const sel = () => set.model.view().selected?.slice(-2) ?? null;
  /** Down to the row that asks for more. */
  const toMore = () => {
    set.model.move(count);
    expect(set.model.view().selected).toBe("more:text");
  };
  return { ...set, texts, opened, sel, toMore };
}

describe("“More results”", () => {
  it("keeps the selection while the part is on its way, and Enter asks only once", () => {
    const { model, texts, opened, toMore, drawn } = listing();
    toMore();
    const before = drawn();
    model.enter("here");
    expect(model.view().rows.at(-1)).toMatchObject({ kind: "more", busy: true });
    // Not thrown to the first row, where the next Enter would open a page nobody chose.
    expect(model.view().selected).toBe("more:text");
    expect(drawn()).toEqual(before);
    model.enter("here");
    model.enter("here");
    expect(texts.source.more).toHaveBeenCalledOnce();
    expect(opened).toEqual([]);
  });

  it("selects the first page of the part when it is there, and moves nothing above it", () => {
    const { model, texts, toMore, drawn, sel, opened } = listing();
    toMore();
    const before = drawn().slice(0, 3);
    model.enter("here");
    texts.part(hits(0x40, 2), moreFollow());
    expect(drawn()).toEqual([...before, "pages:40", "pages:41", "pages:xt"]);
    expect(sel()).toBe("40");
    model.enter("here");
    expect(opened).toEqual(["40"]);
  });

  it("selects none when the part brings no page and nothing follows", () => {
    const { model, texts, toMore, drawn } = listing();
    toMore();
    model.enter("here");
    texts.part([], null);
    expect(drawn()).toHaveLength(3);
    expect(model.view().selected).toBeNull();
  });

  it("stays selected when the part does not come, and the list says so", () => {
    const { model, texts, toMore } = listing();
    toMore();
    model.enter("here");
    texts.partFailed();
    expect(model.view()).toMatchObject({
      selected: "more:text",
      textNote: { note: "more_failed" },
    });
    expect(model.view().lines).toEqual([
      "More results could not be loaded. Choose “More results” to try again.",
    ]);
    model.enter("here");
    expect(texts.source.more).toHaveBeenCalledTimes(2);
  });

  it("says that the part did not come also while the index is being built", () => {
    const { model, texts, toMore } = listing();
    const { answer } = texts.source.state();
    if (answer === null) throw new Error("there is no answer");
    texts.set({ answer: { ...answer, index: { index: "building" } } });
    expect(model.view().textNote).toEqual({ note: "building" });
    toMore();
    model.enter("here");
    texts.partFailed();
    expect(model.view().textNote).toEqual({ note: "more_failed" });
  });

  it("leaves a selection that somebody moved meanwhile where they put it", () => {
    const { model, texts, toMore, sel } = listing();
    toMore();
    model.enter("here");
    model.move(-1);
    expect(sel()).toBe("32");
    texts.part(hits(0x40, 2), null);
    expect(sel()).toBe("32");
  });

  it("is forgotten by the next key: the part belongs to another question", () => {
    const { model, texts, toMore, answer } = listing();
    toMore();
    model.enter("here");
    model.type("hits");
    answer("hits", budget);
    texts.found(hits(0x50, 2));
    expect(model.view().selected).toBe(budget.id);
  });
});

describe("the row that asks for all pages found by title", () => {
  const many = (count: number) =>
    Array.from({ length: count }, (_, at) => aNode(0x60 + at, { title: `Budget ${at}` }));

  it("counts them while the index found fewer than it looks for, and says “more” at its limit", () => {
    const texts = textSource();
    const { model, answer } = setUp(lists({}, many(60)), texts.source);
    const label = () => model.view().rows.find((row) => row.kind === "more")?.label;
    model.type("budget");
    answer("budget", ...many(49));
    expect(label()).toBe("All 49 pages with this in their title");
    // The index stops at fifty: there may be sixty, and nobody knows.
    answer("budget", ...many(50));
    expect(label()).toBe("More pages with this in their title");
  });

  it("is asked anew after the next key: all of one answer is not all of the next", () => {
    const texts = textSource();
    const { model, answer, drawn } = setUp(lists({}, many(9)), texts.source);
    model.type("budget");
    answer("budget", ...many(9));
    model.more("more:pages");
    expect(drawn().filter((row) => row.startsWith("pages:"))).toHaveLength(9);
    model.type("budget ");
    answer("budget", ...many(9));
    expect(drawn().filter((row) => row.startsWith("pages:"))).toHaveLength(6);
  });
});
