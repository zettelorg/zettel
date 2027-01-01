import { describe, expect, it } from "vitest";

import { nothingNear } from "./near";
import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS } from "./model";
import { budget, lists, setUp, textSource } from "./model-testing";
import { heardOf, linesOf, type Said } from "./sentences";

/**
 * What the list says about itself, to the eye and to the ear: the same sentences, from one place,
 * and never "nothing found" where nobody looked.
 */

const quiet: Said = {
  note: null,
  textNote: null,
  words: "ledger",
  chips: 0,
  picking: null,
  pending: [],
  unread: [],
  readAs: [],
  near: nothingNear,
  query: null,
  titlesOnly: false,
  building: false,
};

describe("how the words were read", () => {
  const query = { ignored: ["the"], excluded: [], not_found: [] };

  it.each<[string, Partial<Said>, string[]]>([
    ["a common word", { query }, []],
    [
      "words that no page has",
      { query: { ...query, not_found: ["xylotrope", "alone files"] } },
      ["No page has “xylotrope”, “alone files”."],
    ],
    [
      "one that was read as another",
      {
        query: { ...query, not_found: ["anual"] },
        readAs: [{ typed: "Anual", words: ["annual"] }],
      },
      ["Read “Anual” as “annual”."],
    ],
    [
      "one, where nothing was found at all",
      { note: "nothing", query: { ...query, not_found: ["ledger"] } },
      ["Nothing found for “ledger”."],
    ],
    [
      "a word behind a dash",
      { query: { ...query, excluded: ["lentil"] } },
      ["Pages with “lentil” are left out, for the dash before it."],
    ],
  ])("%s", (_, said, lines) => {
    expect(linesOf({ ...quiet, ...said })).toEqual(lines);
  });
});

describe("the lines under the list", () => {
  it.each<[string, Partial<Said>, string[]]>([
    ["nothing found", { note: "nothing" }, ["Nothing found for “ledger”."]],
    [
      "nothing with filters",
      { note: "nothing", chips: 2 },
      ["No page with these filters has “ledger”."],
    ],
    [
      "nothing with filters alone",
      { note: "nothing", chips: 2, words: "" },
      ["Nothing found with these filters."],
    ],
    [
      "the server refused, and nothing else was found",
      { note: "nothing", textNote: { note: "refused" } },
      ["The server cannot search right now."],
    ],
    [
      "the same with filters, where the server is all there is",
      { note: "nothing", chips: 1, textNote: { note: "refused" } },
      ["The server cannot search right now."],
    ],
    [
      "the server did not answer",
      { note: "nothing", textNote: { note: "unreachable" } },
      ["The server did not answer, so the text of pages was not searched."],
    ],
    [
      "the server is still reading, and found nothing yet",
      { note: "nothing", textNote: { note: "building" } },
      [
        "Nothing found so far.",
        "The server is still reading the text of pages: something may be missing.",
      ],
    ],
    [
      "what was typed matches too much to look through",
      { note: "nothing", textNote: { note: "too_broad" } },
      ["This search matches too much to look through. Add a word or a filter."],
    ],
    [
      "titles were found, and the server refused",
      { textNote: { note: "refused" } },
      ["The server cannot search right now."],
    ],
    [
      "how a word was read",
      { readAs: [{ typed: "anual", words: ["annual", "manual"] }] },
      ["Read “anual” as “annual” or “manual”."],
    ],
  ])("%s", (_, change, lines) => {
    expect(linesOf({ ...quiet, ...change })).toEqual(lines);
  });

  it("never say that nothing was found after a failure, whatever else is true", () => {
    for (const note of ["refused", "unreachable", "too_broad"] as const) {
      for (const chips of [0, 3]) {
        const lines = linesOf({ ...quiet, note: "nothing", chips, textNote: { note } });
        expect(lines.join(" ")).not.toMatch(/nothing found/i);
      }
    }
  });
});

describe("what a screen reader hears", () => {
  it("is how much was found, then the lines that the screen shows", () => {
    const lines = ["The server cannot search right now."];
    expect(heardOf([], lines, null)).toBe("The server cannot search right now.");
    expect(heardOf([], [], null)).toBe("");
    expect(heardOf([], ["Nothing found for “x”."], "New page “x” in Private")).toBe(
      "Nothing found for “x”. Arrow down for: New page “x” in Private",
    );
  });
});

describe("the switcher, when the server cannot search", () => {
  function failing() {
    const texts = textSource();
    const set = setUp(lists(), texts.source);
    return { ...set, texts };
  }

  it.each(["refused", "unreachable"] as const)(
    "says that it %s to eye and ear alike, and to neither that nothing was found",
    (failure) => {
      const { model, answer, texts, pass } = failing();
      model.type("ledger");
      answer("ledger");
      texts.fail(failure);
      pass(REST_MS);
      pass(ANNOUNCE_MS);
      const { lines, announcement } = model.view();
      expect(lines).toHaveLength(1);
      expect(announcement).toBe(lines[0]);
      expect(announcement).not.toMatch(/nothing found/i);
    },
  );

  it("says what was found by title, and then that the text was not searched", () => {
    const { model, answer, texts, pass } = failing();
    model.type("budget");
    answer("budget", budget);
    texts.fail("refused");
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("1 page. The server cannot search right now.");
  });

  it("says that the server is still reading, with what it found so far or that it found nothing yet", () => {
    const { model, answer, texts, pass } = failing();
    model.type("ledger");
    answer("ledger");
    texts.found([], { index: { index: "building" } });
    pass(REST_MS);
    pass(ANNOUNCE_MS);
    const read = "The server is still reading the text of pages: something may be missing.";
    expect(model.view().lines).toEqual(["Nothing found so far.", read]);
    expect(model.view().announcement).toBe(`Nothing found so far. ${read}`);

    model.type("ledgers");
    answer("ledgers");
    texts.found([aHit(aNode(40))], { index: { index: "building" } });
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toMatch(/^1 page\. The server is still reading/);
  });
});

describe("a word that the server did not find, beside pages that it found", () => {
  const lacking = { query: { ignored: [], excluded: [], not_found: ["ledger"] } };
  const building = { ...lacking, index: { index: "building" as const } };
  const linesFor = (typed: string, changes: typeof lacking | typeof building) => {
    const texts = textSource();
    const { model } = setUp(lists(), texts.source);
    model.type(typed);
    texts.found([aHit(budget)], changes);
    return model.view().lines;
  };

  it("is on no page", () => {
    expect(linesFor("budget ledger", lacking)).toEqual(["No page has “ledger”."]);
  });

  it("is on none so far while the server is still reading", () => {
    expect(linesFor("budget ledger", building)).toContain("No page has “ledger” so far.");
  });

  it("is in no title where only titles were searched: it can stand in a text", () => {
    expect(linesFor("title: budget ledger", lacking)).toEqual(["No title has “ledger”."]);
    expect(linesFor("title: budget ledger", building)).toContain("No title has “ledger” so far.");
  });
});
