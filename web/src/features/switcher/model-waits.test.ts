import { describe, expect, it } from "vitest";

import { knownIn, type Nameable } from "@/features/search";
import { buildTree } from "@/features/tree";
import { testId } from "@/test/ids";
import { aNode, aSpace } from "@/test/pages";
import { aHit } from "@/test/search";

import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS } from "./model";
import { budget, lists, pie, plan, setUp, textSource } from "./model-testing";

/**
 * A filter that is written by name can name a tag or a person, and those are asked of the server
 * when the first filter names one. Until they are there it is not known what to ask: nothing is
 * asked in its place, and Enter waits.
 */

const work = { id: testId("TagId", 1), name: "work" };
const ios = { id: testId("TagId", 2), name: "iOS" };
const bruno = { id: testId("UserId", 2), name: "Bruno Albrecht" };
const ana = { id: testId("UserId", 3), name: "Ana Lima" };
const anna = { id: testId("UserId", 4), name: "Anna Braun" };
const zebra = aNode(31, { title: "Zebra" });
const pages = [budget, plan, pie];
const sources = {
  tree: buildTree(pages),
  spaces: [aSpace(1, { name: "Home" })],
  me: testId("UserId", 1),
};
const NOW = Date.parse("2026-12-26T10:00:00Z");
const known = (change: Partial<Nameable> = {}) =>
  knownIn({
    sources,
    tags: "loading",
    people: "loading",
    onScreen: null,
    now: () => NOW,
    ...change,
  });
const there = known({ tags: [work, ios], people: [bruno, ana, anna] });

function waiting(first = known()) {
  const texts = textSource();
  const set = setUp(lists({ known: first }, pages), texts.source);
  const opened: string[] = [];
  set.model.onChosen((row) => {
    if (row.kind === "choice") set.model.addChip(row.chip);
    else opened.push(row.key.slice(-2));
  });
  const arrive = (now = there) => {
    set.model.setLists(lists({ known: now }, pages));
  };
  /** Everything that was asked of the server and of this browser's index, as text. */
  const everAsked = () => [
    ...texts.source.ask.mock.calls.flatMap(([question]) =>
      question === null ? [] : [question.text],
    ),
    ...set.titles.ask.mock.calls.map(([text]) => text),
  ];
  const labels = () => set.model.view().chips.map(({ label }) => label);
  return { ...set, texts, opened, arrive, everAsked, labels };
}

describe.each([
  ["tag:work zebra", "Tag: work", { filter: "tag", tag_id: work.id }, "Loading the tags…"],
  [
    "by:bruno zebra",
    "By Bruno Albrecht",
    { filter: "created_by", user_id: bruno.id },
    "Loading the people…",
  ],
])("%o, written before its list is there", (text, label, filter, line) => {
  it("asks nobody anything, and keeps the filter in the box as it was typed", () => {
    const { model, texts, everAsked } = waiting();
    model.type(text);
    expect(texts.asked()).toBeNull();
    expect(everAsked().filter((asked) => asked !== "")).toEqual([]);
    expect(model.view()).toMatchObject({ text, chips: [], pending: true, lines: [line] });
  });

  it("is the filter once the list is there, and was never searched as words", () => {
    const { model, texts, arrive, everAsked, labels } = waiting();
    model.type(text);
    arrive();
    expect(labels()).toEqual([label]);
    expect(model.view().text).toBe("zebra");
    expect(model.view().lines).not.toContain(line);
    expect(texts.asked()).toEqual({ text: "zebra", filters: [filter] });
    expect(everAsked().filter((asked) => asked.includes(":"))).toEqual([]);
  });

  it("makes Enter wait: for the list, then for the answer with the filter", () => {
    const { model, texts, arrive, opened, answer } = waiting();
    model.type(text);
    model.enter("here");
    // A title would match the words meanwhile. It is not the answer to what was typed.
    answer("zebra", budget);
    expect(opened).toEqual([]);
    arrive();
    expect(opened).toEqual([]);
    texts.found([aHit(zebra), aHit(budget)]);
    expect(opened).toEqual(["1f"]);
  });
});

describe("a filter that is being typed before its list is there", () => {
  it("says that the list is on its way, at once, and never that nothing is called so", () => {
    const { model, pass } = waiting();
    model.type("zebra tag:wo");
    pass(REST_MS);
    pass(ANNOUNCE_MS);
    expect(model.view()).toMatchObject({ picking: "tag", lines: ["Loading the tags…"], rows: [] });
    expect(model.view().announcement).toBe("");
  });

  it("makes Enter wait for the list, and then takes its first choice", () => {
    const { model, arrive, labels, opened } = waiting();
    model.type("zebra tag:wo");
    model.enter("here");
    arrive();
    expect(labels()).toEqual(["Tag: work"]);
    expect(model.view().text).toBe("zebra ");
    expect(opened).toEqual([]);
  });

  it("says so when the list could not be had, or holds nothing", () => {
    const { model, pass } = waiting(known({ tags: "unavailable" }));
    model.type("tag:w");
    expect(model.view().lines).toEqual(["The tags could not be loaded."]);
    model.setLists(lists({ known: known({ tags: [] }) }, pages));
    pass(REST_MS);
    expect(model.view().lines).toEqual(["No tag called “w”."]);
    model.type("tag:");
    pass(REST_MS);
    expect(model.view().lines).toEqual(["This workspace has no tags yet."]);
    model.type("edited:foo");
    pass(REST_MS);
    expect(model.view().lines[0]).toMatch(/^“foo” says no time\. Try today, yesterday, week/);
  });

  it("lists a name as its owner wrote it", () => {
    const { model } = waiting(there);
    model.type("tag:");
    const offered = model.view().rows.flatMap((row) => (row.kind === "choice" ? [row.label] : []));
    expect(offered).toEqual(["work", "iOS"]);
  });
});

describe("a written filter that is not understood", () => {
  it.each<[string, RegExp]>([
    [
      "by:zed budget",
      /^No person called “zed”, so “by:zed” is searched as words\. Put a name of several words in quotes/,
    ],
    [
      "by:an budget",
      /^More than one person has “an” in its name, so “by:an” is searched as words\. Write more of the name/,
    ],
    [
      "edited:tomorrow budget",
      /^“edited:tomorrow” says no time, and is searched as words\. Try today, yesterday, week, month, year/,
    ],
  ])("%o stays words, and a line says so and what would be understood", (text, line) => {
    const { model, texts, answer, pass } = waiting(there);
    model.type(text);
    answer(text, budget);
    texts.found([]);
    expect(model.view()).toMatchObject({ text, chips: [] });
    expect(texts.asked()?.text).toBe(text);
    const [said] = model.view().lines.filter((one) => line.test(one));
    expect(said).toBeDefined();
    // A screen reader hears the same sentence, after what was found.
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe(`1 page. ${said}`);
  });

  it("says that the tags could not be loaded, and searches the words", () => {
    const { model, texts } = waiting(known({ tags: "unavailable" }));
    model.type("tag:work zebra");
    expect(texts.asked()?.text).toBe("tag:work zebra");
    expect(model.view().lines).toContain(
      "The tags could not be loaded, so “tag:work” is searched as words.",
    );
  });

  it("is a filter when a part of the name has one match, or the name is in quotes", () => {
    const { model, labels } = waiting(there);
    model.type('by:bruno by:"ana lima" budget');
    expect(labels()).toEqual(["By Bruno Albrecht", "By Ana Lima"]);
    expect(model.view()).toMatchObject({
      text: "budget",
      lines: ["Looking in the text of pages…"],
    });
  });
});
