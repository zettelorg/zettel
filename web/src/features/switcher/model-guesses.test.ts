import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import type { Offer } from "./actions";
import { GUESS_AFTER_MS } from "./guesses";
import { ANNOUNCE_MS, type SwitcherModel } from "./model";
import { budget, lists, pie, plan, setUp, textSource } from "./model-testing";

/**
 * The browser finds titles at once, and some of them only resemble what was typed. Those wait
 * for the server: it may have pages with all of it, and then those are meant.
 */

const zebra = aNode(4, { title: "Zebra" });
const pages = [budget, plan, pie, zebra];
const guessedHit = (page: typeof budget) => aHit(page, { certainty: "guessed" });

function start(changes = {}) {
  const texts = textSource();
  const set = setUp(lists(changes, pages), texts.source);
  const opened: string[] = [];
  set.model.onChosen((row) => opened.push(row.key.slice(-2)));
  return { ...set, ...texts, opened };
}

const sel = (model: SwitcherModel) => model.view().selected?.slice(-2) ?? null;
const said = (model: SwitcherModel) => model.view().lines.join(" ");

describe("a title that only resembles what was typed", () => {
  it("is held back while the server has not answered, and one that has all of it is shown at once", () => {
    const { model, guess, keys } = start();
    model.type("budgt plan");
    guess("budgt plan", [plan], [budget]);
    expect(keys()).toEqual(["pages:02"]);
    expect(sel(model)).toBe("02");
  });

  it("is dropped when the server has a page with all that was typed", () => {
    const { model, guess, found, keys } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    found([aHit(pie)]);
    expect(keys()).toEqual(["text:03"]);
    expect(sel(model)).toBe("03");
  });

  it("is shown when the server has nothing, in a group of its own, and Enter opens the first", () => {
    const { model, guess, found, keys } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    expect(keys()).toEqual([]);
    found([]);
    expect(keys()).toEqual(["similar:01", "similar:02"]);
    expect(sel(model)).toBe("01");
    expect(model.view().dimmed).toBe(false);
    expect(said(model)).not.toContain("Nothing found");
  });

  it("is shown when the server has only guesses too, and a page is not listed twice", () => {
    const { model, guess, found, keys } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget]);
    found([guessedHit(budget), guessedHit(pie)]);
    expect(keys()).toEqual(["similar:01", "text:03"]);
    expect(sel(model)).toBe("01");
  });

  it.each(["unreachable", "refused", "too_broad"] as const)(
    "is shown when the server cannot be asked: %s",
    (failure) => {
      const { model, guess, fail, keys } = start();
      model.type("bugdet");
      guess("bugdet", [], [budget]);
      fail(failure);
      expect(keys()).toEqual(["similar:01"]);
      expect(sel(model)).toBe("01");
    },
  );

  it("is shown at once where the server is not asked: one letter, or no server at all", () => {
    const { model, guess, keys, source } = start();
    model.type("b");
    expect(source.ask).toHaveBeenLastCalledWith(null);
    guess("b", [budget], [zebra]);
    expect(keys()).toEqual(["pages:01", "similar:04"]);

    const alone = setUp(lists({}, pages));
    alone.model.type("bugdet");
    alone.guess("bugdet", [], [budget]);
    expect(alone.keys()).toEqual(["similar:01"]);
  });

  it("comes below everything that was on screen, so that no row moves", () => {
    // The offer to make a page of what was typed is there as soon as the titles have answered.
    const offer: Offer = { id: "new_named", place: "Private", make: () => undefined };
    const { model, guess, found, keys } = start({ offers: [offer] });
    model.type("plan budgt");
    guess("plan budgt", [plan], [budget]);
    expect(keys()).toEqual(["pages:02", "actions:ed"]);
    found([guessedHit(pie)]);
    expect(keys()).toEqual(["pages:02", "actions:ed", "similar:01", "text:03"]);
    // The page with all of it was selected, and still is.
    expect(sel(model)).toBe("02");
  });

  it("stays where it is when the index of titles answers the same question anew", () => {
    const { model, guess, found, keys } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget]);
    found([]);
    // Somebody renamed a page: the index is asked again, by itself.
    guess("bugdet", [], [budget, plan]);
    expect(keys()).toEqual(["similar:01", "similar:02"]);
    expect(sel(model)).toBe("01");
  });

  it("waits anew with every key", () => {
    const { model, guess, found, keys, drawn } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget]);
    found([]);
    model.type("bugdet p");
    guess("bugdet p", [], [plan]);
    // The rows of the question before stay, dimmed, and the guess for this one is not among them.
    expect(drawn()).toEqual(["similar:01"]);
    expect(model.view().dimmed).toBe(true);
    found([]);
    expect(keys()).toEqual(["similar:02"]);
  });

  it("shows at most five of them beside what the server finds", () => {
    const many = Array.from({ length: 8 }, (_, n) => aNode(40 + n, { title: `Budgets ${n}` }));
    const texts = textSource();
    const set = setUp(lists({}, [...pages, ...many]), texts.source);
    set.model.type("bugdet");
    set.guess("bugdet", [], many);
    texts.found([]);
    expect(set.keys()).toHaveLength(5);
  });
});

describe("that nothing was found", () => {
  it("is never said while a guess is held back, however long the server takes", () => {
    const { model, guess, found, pass } = start();
    model.type("pie");
    guess("pie", [pie], []);
    found([aHit(zebra)]);
    // The rows of that answer hold their place while the next one is on its way.
    model.type("piee");
    guess("piee", [], [pie]);
    pass(10 * GUESS_AFTER_MS);
    expect(said(model)).not.toContain("Nothing found");
    expect(model.view().note).toBeNull();
    expect(model.view().rows.some((row) => row.group === "similar")).toBe(false);
    found([]);
    expect(model.view().rows.map((row) => row.group)).toEqual(["similar"]);
    expect(said(model)).not.toContain("Nothing found");
  });

  it("is said when the server has nothing and no title resembles it either", () => {
    const { model, guess, found, pass } = start();
    model.type("qqq");
    guess("qqq", [], []);
    found([]);
    pass(GUESS_AFTER_MS);
    expect(said(model)).toBe("Nothing found for “qqq”.");
  });
});

describe("a server that takes long", () => {
  it("has the guesses shown after a moment, and none of them selected", () => {
    const { model, guess, keys, pass } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    pass(GUESS_AFTER_MS - 1);
    expect(keys()).toEqual([]);
    pass(1);
    expect(keys()).toEqual(["similar:01", "similar:02"]);
    expect(model.view().dimmed).toBe(false);
    // The server may still have the page that was meant: Enter does not open a guess by itself.
    expect(sel(model)).toBeNull();
  });

  it("leaves the guesses where they are when it then has pages with all of it, which come below", () => {
    const { model, guess, found, keys, pass } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    pass(GUESS_AFTER_MS);
    found([aHit(pie), aHit(budget)]);
    // Nothing went, and nothing moved. The first page with all of it is the one Enter opens.
    expect(keys()).toEqual(["similar:01", "similar:02", "text:03"]);
    expect(sel(model)).toBe("03");
  });

  it("keeps the selection on a guess that somebody chose with the arrow keys meanwhile", () => {
    const { model, guess, found, pass } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    pass(GUESS_AFTER_MS);
    model.move(1);
    model.move(1);
    expect(sel(model)).toBe("02");
    found([aHit(pie)]);
    expect(sel(model)).toBe("02");
  });

  it("makes the first guess the one Enter opens once it has nothing better", () => {
    const { model, guess, found, pass } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    pass(GUESS_AFTER_MS);
    found([]);
    expect(sel(model)).toBe("01");
  });

  it("counts the moment from the last key", () => {
    const { model, guess, keys, pass } = start();
    model.type("bugde");
    pass(GUESS_AFTER_MS - 1);
    model.type("bugdet");
    guess("bugdet", [], [budget]);
    pass(GUESS_AFTER_MS - 1);
    expect(keys()).toEqual([]);
    pass(1);
    expect(keys()).toEqual(["similar:01"]);
  });
});

describe("Enter before the server has answered", () => {
  it("waits, and opens the first guess when the server has nothing", () => {
    const { model, guess, found, opened } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    model.enter("here");
    expect(opened).toEqual([]);
    found([]);
    expect(opened).toEqual(["01"]);
  });

  it("opens the page that the server finds, and no guess", () => {
    const { model, guess, found, opened } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    model.enter("here");
    found([aHit(pie)]);
    expect(opened).toEqual(["03"]);
  });

  it("goes on waiting when the guesses are shown meanwhile, and opens what the server finds", () => {
    const { model, guess, found, opened, pass } = start();
    model.type("bugdet");
    guess("bugdet", [], [budget, plan]);
    model.enter("here");
    pass(GUESS_AFTER_MS);
    expect(opened).toEqual([]);
    found([aHit(pie)]);
    expect(opened).toEqual(["03"]);
  });
});

describe("what is said of the guesses", () => {
  it("counts them as what they are", () => {
    const { model, guess, found, pass } = start();
    model.type("plan budgt");
    guess("plan budgt", [plan], [budget, pie]);
    found([]);
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("1 page, 2 similar titles");
  });

  it("asks for the other pages found by title, and selects the first of those", () => {
    const more = Array.from({ length: 7 }, (_, n) => aNode(81 + n, { title: `Plan ${n}` }));
    const texts = textSource();
    const set = setUp(lists({}, [...pages, ...more]), texts.source);
    set.model.type("plan budgt");
    set.guess("plan budgt", more, [budget]);
    texts.found([]);
    expect(set.keys().slice(0, 7)).toEqual([
      "pages:51",
      "pages:52",
      "pages:53",
      "pages:54",
      "pages:55",
      "pages:es",
      "similar:01",
    ]);
    set.model.more("more:pages");
    expect(sel(set.model)).toBe("56");
    expect(set.keys().at(-1)).toBe("similar:01");
  });
});
