import { describe, expect, it } from "vitest";

import { knownIn } from "@/features/search";
import { buildTree } from "@/features/tree";
import { testId } from "@/test/ids";
import { aChild, aSpace } from "@/test/pages";
import { aHit } from "@/test/search";

import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS, type Lists } from "./model";
import { budget, lists, pie, plan, setUp, textSource } from "./model-testing";

const recipes = { id: testId("TagId", 1), name: "recipes" };
const drafts = { id: testId("TagId", 2), name: "drafts" };
const bob = { id: testId("UserId", 2), name: "Bob" };
const soup = aChild(4, 3, { title: "Soup" });
const pages = [budget, plan, pie, soup];
const sources = {
  tree: buildTree(pages),
  spaces: [aSpace(1, { name: "Home" })],
  me: testId("UserId", 1),
};
const known = knownIn({ sources, tags: [recipes, drafts], people: [bob], onScreen: pie.id });
const tagged = { filter: "tag", tag_id: recipes.id };

/** A model that knows the tags and people of the workspace, and chooses as the screen does. */
function filtering(changes: Partial<Lists> = {}) {
  const texts = textSource();
  const set = setUp(lists({ known, ...changes }, pages), texts.source);
  const opened: string[] = [];
  set.model.onChosen((row) => {
    if (row.kind === "choice") set.model.addChip(row.chip);
    else opened.push(row.key.slice(-2));
  });
  const labels = () => set.model.view().chips.map(({ label }) => label);
  const offered = () =>
    set.model.view().rows.flatMap((row) => (row.kind === "choice" ? [row.label] : []));
  return { ...set, texts, opened, labels, offered };
}

describe("a filter that is written out in the box", () => {
  it("becomes a chip and leaves the text, and the server is asked with it", () => {
    const { model, texts, labels } = filtering();
    model.type("soup tag:recipes ");
    expect(labels()).toEqual(["Tag: recipes"]);
    expect(model.view().text).toBe("soup ");
    // A space at the end of the words is no other question.
    expect(texts.asked()).toEqual({ text: "soup", filters: [tagged] });
  });

  it("is added to those that are there, each once", () => {
    const { model, labels } = filtering();
    model.type("tag:recipes ");
    model.type("by:bob tag:recipes edited:week soup");
    expect(labels()).toEqual(["Tag: recipes", "By Bob", "Edited in the last 7 days"]);
    expect(model.view().text).toBe("soup");
  });

  it("takes the space before the words along, as when two are typed one after the other", () => {
    const { model, labels } = filtering();
    for (const text of ["title:", " ", " edited:week", " edited:week "]) model.type(text);
    expect(labels()).toEqual(["Titles only", "Edited in the last 7 days"]);
    expect(model.view().text).toBe("");
  });

  it("is no filter after a >, where the words are for actions", () => {
    const { model, labels } = filtering();
    model.type("> tag:recipes ");
    expect(labels()).toEqual([]);
    expect(model.view().text).toBe("> tag:recipes ");
  });

  it("is read again when the tags arrive after it was typed", () => {
    const { model, labels } = filtering({
      known: knownIn({ sources, tags: [], people: [], onScreen: null }),
    });
    model.type("tag:recipes soup");
    expect(labels()).toEqual([]);
    model.setLists(lists({ known }, pages));
    expect(labels()).toEqual(["Tag: recipes"]);
    expect(model.view().text).toBe("soup");
  });

  it("stops at twenty, which is as many as the server takes", () => {
    const tags = Array.from({ length: 25 }, (_, at) => ({
      id: testId("TagId", at + 1),
      name: `tag${at + 1}`,
    }));
    const { model, labels } = filtering({
      known: knownIn({ sources, tags, people: [], onScreen: null }),
    });
    model.type(`${tags.map(({ name }) => `tag:${name}`).join(" ")} `);
    expect(labels()).toEqual(tags.slice(0, 20).map(({ name }) => `Tag: ${name}`));
  });
});

describe("with a filter chosen", () => {
  it("everything listed is what the server found, under one heading", () => {
    const { model, texts, drawn, titles } = filtering();
    model.type("tag:recipes bud");
    // This browser does not know which pages have a tag: its own index is not asked.
    expect(titles.ask).toHaveBeenLastCalledWith("");
    texts.found([aHit(budget), aHit(soup)]);
    expect(drawn()).toEqual(["results:01", "results:04"]);
    expect(model.view()).toMatchObject({ selected: budget.id, note: null });
  });

  it("no words at all ask for a list, as for the pages of a tag", () => {
    const { model, texts, drawn } = filtering();
    model.type("tag:recipes ");
    expect(texts.asked()).toEqual({ text: "", filters: [tagged] });
    texts.found([aHit(soup)]);
    expect(drawn()).toEqual(["results:04"]);
  });

  it("Enter waits for the server's answer, and opens its first page", () => {
    const { model, texts, opened } = filtering();
    model.type("tag:recipes ");
    model.enter("here");
    texts.found([aHit(soup), aHit(budget)]);
    expect(opened).toEqual(["04"]);
  });

  it("says that nothing was found with these filters, and what is listed without them", () => {
    const { model, answer, texts, pass, drawn } = filtering();
    model.type("tag:recipes bud");
    texts.found([]);
    pass(REST_MS);
    pass(ANNOUNCE_MS);
    expect(model.view()).toMatchObject({ note: "nothing", rows: [] });
    expect(model.view().announcement).toBe("No page with these filters has “bud”.");
    model.removeChip(null);
    answer("bud", budget);
    expect(model.view().chips).toEqual([]);
    expect(drawn()).toEqual(["pages:01"]);
  });

  it("each can be taken back: by its button, or by Backspace before the first letter", () => {
    const { model, texts, labels } = filtering();
    model.type("tag:recipes by:bob soup");
    model.removeChip("tag:" + recipes.id);
    expect(labels()).toEqual(["By Bob"]);
    expect(texts.asked()?.filters).toEqual([{ filter: "created_by", user_id: bob.id }]);
    model.removeLastChip();
    expect(labels()).toEqual([]);
    expect(texts.asked()).toEqual({ text: "soup", filters: [] });
    model.removeLastChip();
    expect(model.view().text).toBe("soup");
  });

  it("is told to a screen reader as so many results", () => {
    const { model, texts, pass } = filtering();
    model.type("tag:recipes ");
    texts.found([aHit(soup), aHit(budget)]);
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("2 results");
  });
});

describe("a filter that is being typed", () => {
  it("offers what it can become, the first of them selected, and asks nobody meanwhile", () => {
    const { model, texts, titles, offered, drawn } = filtering();
    model.type("soup tag:");
    expect(model.view()).toMatchObject({ picking: "tag", text: "soup tag:" });
    expect(offered()).toEqual(["recipes", "drafts"]);
    expect(drawn()).toEqual(["pick_tag:01", "pick_tag:02"]);
    expect(model.view().selected).toBe(`choice:tag:${recipes.id}`);
    expect(texts.asked()).toBeNull();
    expect(titles.ask).toHaveBeenLastCalledWith("");
    model.type("soup tag:dr");
    expect(offered()).toEqual(["drafts"]);
  });

  it("becomes a chip with Enter, and the words before it are looked for again", () => {
    const { model, texts, labels, opened } = filtering();
    model.type("soup tag:dr");
    model.enter("here");
    expect(labels()).toEqual(["Tag: drafts"]);
    expect(model.view()).toMatchObject({ picking: null, text: "soup " });
    expect(texts.asked()).toEqual({
      text: "soup",
      filters: [{ filter: "tag", tag_id: drafts.id }],
    });
    expect(opened).toEqual([]);
  });

  it("offers the open page and those above it first, for a search inside a page", () => {
    const { model, offered } = filtering({
      known: knownIn({ sources, tags: [], people: [], onScreen: soup.id }),
    });
    model.type("in:");
    expect(offered()).toEqual(["Soup", "Apple pie"]);
    model.type("in:bud");
    expect(offered()).toEqual(["Budget", "Budget plan"]);
  });

  it("offers whoever asks as “me” first, the days by their words, and a date that was typed", () => {
    const { model, offered } = filtering();
    model.type("by:");
    expect(offered()).toEqual(["Me", "Bob"]);
    model.type("edited:");
    expect(offered()).toEqual([
      "Today",
      "Yesterday",
      "In the last 7 days",
      "In the last 30 days",
      "In the last 365 days",
    ]);
    model.type("created:2026-12");
    expect(offered()).toEqual(["2026-12-01 to 2026-12-31"]);
  });

  it("says so when nothing is called that, by the name that was typed", () => {
    const { model, pass } = filtering();
    model.type("soup tag:zzz");
    pass(REST_MS);
    expect(model.view()).toMatchObject({ note: "nothing", words: "zzz", picking: "tag", rows: [] });
  });

  it("begins with its button as with its name, after a space where words stand before", () => {
    const { model } = filtering();
    model.startFilter("tag");
    expect(model.view().text).toBe("tag:");
    model.type("soup");
    model.startFilter("by");
    expect(model.view()).toMatchObject({ text: "soup by:", picking: "by" });
  });

  it("is told to a screen reader as so many to choose from", () => {
    const { model, pass } = filtering();
    model.type("tag:");
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("2 to choose from");
  });
});

describe("an input method", () => {
  it("is passed on to whoever asks the server", () => {
    const { model, texts } = filtering();
    model.composing(true);
    model.composing(false);
    expect(texts.source.composing.mock.calls).toEqual([[true], [false]]);
  });
});
