import { describe, expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import { REST_MS } from "./last-rows";
import { ANNOUNCE_MS, type Lists } from "./model";
import { budget, fixed, lists, pie, plan, setUp, textSource, visit } from "./model-testing";

/**
 * What the server finds in the text of pages arrives after everything else. These tests are about
 * that moment: nothing that is on screen moves, and nothing that somebody is about to open is
 * taken from them.
 */

const minutes = aNode(11, { title: "Minutes" });
const ledger = aNode(12, { title: "Ledger" });
const notes = aNode(13, { title: "Notes" });

/** A model that asks the server too, with what was opened. */
function searching(first: Lists = lists()) {
  const texts = textSource();
  const set = setUp(first, texts.source);
  const opened: string[] = [];
  set.model.onChosen((row, target) => {
    opened.push(`${row.key.slice(-2)} ${target}`);
    if (row.kind === "action") row.action.run();
  });
  const sel = () => set.model.view().selected?.slice(-2) ?? null;
  return { ...set, texts, opened, sel };
}

describe("what the server finds in the text of pages", () => {
  it("is listed below the pages found by title, in one list with them", () => {
    const { model, answer, texts, drawn } = searching();
    model.type("budget");
    answer("budget", budget, plan);
    expect(drawn()).toEqual(["pages:01", "pages:02"]);
    texts.found([aHit(minutes), aHit(ledger)]);
    expect(drawn()).toEqual(["pages:01", "pages:02", "pages:0b", "pages:0c"]);
    expect(texts.asked()).toEqual({ text: "budget", filters: [] });
  });

  it("does not repeat a page that is listed above by its title", () => {
    const { model, answer, texts, drawn } = searching();
    model.type("budget");
    answer("budget", budget);
    texts.found([aHit(minutes), aHit(budget), aHit(ledger)]);
    expect(drawn()).toEqual(["pages:01", "pages:0b", "pages:0c"]);
  });

  it("leaves the selected row selected, and puts nothing above it", () => {
    const { model, answer, texts, drawn, sel } = searching();
    model.type("budget");
    answer("budget", budget, plan);
    model.move(1);
    const before = drawn();
    texts.found([aHit(minutes), aHit(ledger)]);
    expect(sel()).toBe("02");
    expect(drawn().slice(0, before.length)).toEqual(before);
  });

  it("leaves an action that somebody moved to selected, and above what arrives late", () => {
    const made: string[] = [];
    const offers = [
      { id: "new_named" as const, place: "Private", make: (title: string) => made.push(title) },
    ];
    const { model, answer, texts, drawn, sel, pass } = searching(lists({ offers }));
    model.type("ledger");
    answer("ledger", budget);
    // The action is shown once the server has taken its time.
    pass(REST_MS);
    model.move(1);
    expect(sel()).toBe("ed");
    texts.found([aHit(minutes), aHit(ledger)]);
    expect(sel()).toBe("ed");
    expect(drawn()).toEqual(["pages:01", "actions:ed", "late:0b", "late:0c"]);
    model.enter("here");
    expect(made).toEqual(["ledger"]);
  });

  it("does not move the selection when another answer brings other pages", () => {
    const { model, answer, texts, sel } = searching();
    model.type("ledger");
    answer("ledger");
    texts.found([aHit(minutes), aHit(ledger)]);
    model.move(1);
    expect(sel()).toBe("0c");
    // The same question is answered again, as after the server has read more pages.
    texts.found([aHit(notes), aHit(minutes), aHit(ledger)]);
    expect(sel()).toBe("0c");
  });
});

describe("Enter, while the server still looks", () => {
  it("opens the page found by title at once, and no late answer changes which", () => {
    const { model, answer, texts, opened } = searching();
    model.type("budget");
    answer("budget", budget);
    model.enter("here");
    expect(opened).toEqual(["01 here"]);
    texts.found([aHit(minutes)]);
    expect(opened).toEqual(["01 here"]);
  });

  it("waits for the server when nothing is selected, and opens the first page it finds", () => {
    const { model, answer, texts, opened, sel } = searching();
    model.type("ledger");
    answer("ledger");
    expect(sel()).toBeNull();
    model.enter("new_tab");
    expect(opened).toEqual([]);
    // Something else changes meanwhile, as when a page is renamed: the Enter still waits.
    model.setLists(lists({ recent: [visit(pie)] }));
    texts.found([aHit(ledger), aHit(minutes)]);
    expect(opened).toEqual(["0c new_tab"]);
  });

  it("opens nothing when the server finds nothing, or cannot answer", () => {
    const { model, answer, texts, opened } = searching();
    model.type("ledger");
    answer("ledger");
    model.enter("here");
    texts.found([]);
    model.type("ledgers");
    answer("ledgers");
    model.enter("here");
    texts.fail("unreachable");
    expect(opened).toEqual([]);
  });

  it("is forgotten when the person types on", () => {
    const { model, answer, texts, opened } = searching(
      lists({ actions: [fixed("trash", "Trash")] }),
    );
    model.type("tras");
    answer("tras");
    model.enter("here");
    model.type("trash");
    answer("trash");
    texts.found([aHit(ledger)]);
    expect(opened).toEqual([]);
  });

  it("is forgotten when the person moves to a row", () => {
    const { model, answer, texts, opened, pass } = searching(
      lists({ actions: [fixed("trash", "Trash")] }),
    );
    model.type("tra");
    answer("tra");
    model.enter("here");
    // The action is listed after a moment: the arrow chooses it, and the Enter before it waits for nothing.
    pass(REST_MS);
    model.move(1);
    texts.found([aHit(minutes)]);
    expect(opened).toEqual([]);
  });

  it("never opens a row that is the answer to an earlier text", () => {
    const { model, answer, texts, opened, drawn, sel } = searching();
    model.type("minutes");
    answer("minutes", pie);
    texts.found([aHit(minutes)]);
    model.type("minutes of");
    answer("minutes of", pie);
    // The row of the question before holds its place, and cannot be chosen.
    expect(drawn()).toEqual(["pages:03", "~pages:0b"]);
    model.move(1);
    expect(sel()).toBe("03");
    model.select(minutes.id);
    expect(sel()).toBe("03");
    texts.found([aHit(ledger)]);
    expect(drawn()).toEqual(["pages:03", "pages:0c"]);
    expect(opened).toEqual([]);
  });

  it("takes the selection from a row that a new answer made stale", () => {
    const { model, answer, texts, sel } = searching();
    model.type("minutes");
    answer("minutes");
    texts.found([aHit(minutes)]);
    expect(sel()).toBe("0b");
    texts.set({ status: "waiting" });
    expect(sel()).toBeNull();
  });
});

describe("saying that nothing was found", () => {
  it("waits for the server, with the last rows dimmed, and then says so", () => {
    const { model, answer, texts, pass, keys } = searching();
    model.type("bud");
    answer("bud", budget);
    texts.found([]);
    model.type("budx");
    answer("budx");
    pass(REST_MS * 3);
    // The typing has long rested, and the server has not answered: nothing is said yet.
    expect(model.view()).toMatchObject({ dimmed: true, note: null, selected: null });
    expect(keys()).toEqual(["pages:01"]);
    texts.found([]);
    expect(model.view()).toMatchObject({ dimmed: false, note: "nothing" });
  });

  it("is not said when the server finds what this browser did not", () => {
    const { model, answer, texts, pass, drawn } = searching();
    model.type("ledger");
    answer("ledger");
    texts.found([aHit(ledger)]);
    pass(REST_MS);
    expect(model.view()).toMatchObject({ dimmed: false, note: null, selected: ledger.id });
    expect(drawn()).toEqual(["pages:0c"]);
  });

  it("is said when the server cannot answer and nothing else was found, with the reason", () => {
    const { model, answer, texts, pass } = searching();
    model.type("ledger");
    answer("ledger");
    texts.fail("unreachable");
    pass(REST_MS);
    expect(model.view()).toMatchObject({ note: "nothing", textNote: { note: "unreachable" } });
  });
});

describe("what the lines say about the search in the text", () => {
  it("that the server looks, only while nothing of it is on screen", () => {
    const { model, answer, texts } = searching();
    model.type("minutes");
    answer("minutes", pie);
    expect(model.view().textNote).toEqual({ note: "searching" });
    texts.found([aHit(minutes)]);
    expect(model.view().textNote).toBeNull();
    model.type("minutes o");
    answer("minutes o", pie);
    expect(model.view().textNote).toBeNull();
  });

  it("that the server has not read every page yet", () => {
    const { model, answer, texts } = searching();
    model.type("minutes");
    answer("minutes");
    texts.found([aHit(minutes)], { index: { index: "building" } });
    expect(model.view().textNote).toEqual({ note: "building" });
  });

  it("that it could not, while the pages found by title still work", () => {
    const { model, answer, texts, opened } = searching();
    model.type("budget");
    answer("budget", budget);
    texts.fail("refused");
    expect(model.view()).toMatchObject({ note: null, textNote: { note: "refused" } });
    model.enter("here");
    expect(opened).toEqual(["01 here"]);
  });

  it("how the server read a word, once its answer is there", () => {
    const { model, answer, texts } = searching();
    model.type("bugdet");
    answer("bugdet");
    const readAs = [{ typed: "bugdet", words: ["budget"] }];
    texts.found([aHit(budget, { reason: { why: "respelled" } })], { readAs });
    expect(model.view().readAs).toEqual(readAs);
    model.type("bugdet p");
    answer("bugdet p");
    expect(model.view().readAs).toEqual([]);
  });

  it("that pages are missing here, only while the server has not answered for all titles", () => {
    const { model, answer, texts } = searching(lists({ complete: false }));
    model.type("budget");
    answer("budget", budget);
    expect(model.view().note).toBe("incomplete");
    // The server looks through every title of the workspace, however many this browser holds.
    texts.found([aHit(minutes)]);
    expect(model.view().note).toBeNull();
    model.type("budgets");
    answer("budgets", budget);
    texts.fail("refused");
    expect(model.view().note).toBe("incomplete");
  });

  it("nothing at all for one letter, for actions, or before anything is typed", () => {
    const { model, answer, texts } = searching(lists({ recent: [visit(pie)] }));
    expect(texts.asked()).toBeNull();
    model.type("b");
    answer("b", budget);
    model.type("> dark");
    expect(texts.asked()).toBeNull();
    expect(model.view().textNote).toBeNull();
  });
});

describe("a screen reader", () => {
  it("hears once what was found, when the server has answered too", () => {
    const { model, answer, texts, pass } = searching();
    const said: string[] = [];
    model.subscribe(() => {
      const { announcement } = model.view();
      if (announcement !== "" && said.at(-1) !== announcement) said.push(announcement);
    });
    model.type("budget");
    answer("budget", budget, plan);
    pass(ANNOUNCE_MS);
    expect(said).toEqual([]);
    texts.found([aHit(minutes)]);
    expect(said).toEqual(["3 pages"]);
  });

  it("hears that nothing was found only when neither found anything", () => {
    const { model, answer, texts, pass } = searching();
    model.type("zzz");
    answer("zzz");
    pass(ANNOUNCE_MS);
    expect(model.view().announcement).toBe("");
    texts.found([]);
    expect(model.view().announcement).toBe("Nothing found for “zzz”.");
  });
});

describe("the pages found by title, while the text of pages is searched too", () => {
  const many = Array.from({ length: 9 }, (_, at) => aNode(20 + at, { title: `Budget ${at}` }));

  it("are the first five, with a row that asks for the rest", () => {
    const { model, answer, texts, drawn, sel } = searching(lists({}, many));
    model.type("budget");
    answer("budget", ...many);
    texts.found([aHit(minutes)]);
    expect(drawn()).toEqual([
      "pages:14",
      "pages:15",
      "pages:16",
      "pages:17",
      "pages:18",
      "pages:es",
      "pages:0b",
    ]);
    expect(model.view().rows[5]).toMatchObject({ label: "All 9 pages with this in their title" });
    // The row is chosen: the rest is listed, and the first of it is selected.
    model.more("more:pages");
    expect(drawn().slice(0, 10)).toEqual([
      ...many.map(({ id }) => `pages:${id.slice(-2)}`),
      "pages:0b",
    ]);
    expect(sel()).toBe("19");
  });

  it("are all listed where the server is not asked", () => {
    const { model, answer, drawn } = setUp(lists({}, many));
    model.type("budget");
    answer("budget", ...many);
    expect(drawn()).toHaveLength(9);
  });
});

describe("closing the switcher", () => {
  it("asks the server nothing more, and keeps no answer for the next time", () => {
    const { model, answer, texts } = searching();
    model.type("budget");
    answer("budget", budget);
    texts.found([aHit(minutes)]);
    model.close();
    expect(texts.asked()).toBeNull();
    expect(texts.source.forget).toHaveBeenCalledOnce();
    expect(model.view()).toMatchObject({ text: "", chips: [], textNote: null });
  });
});

describe("a page that is taken from the reader while the list is open", () => {
  it("is gone from every answer that is kept, also from one that is not on screen then", () => {
    const secret = aNode(14, { title: "Secret" });
    const { model, answer, texts, drawn } = searching(lists({}, [budget, secret]));
    model.type("secret");
    answer("secret");
    texts.found([aHit(secret)]);
    // She types on, and another answer is on screen when the page is restricted.
    model.type("secretx");
    answer("secretx");
    texts.found([]);
    model.setLists(lists({}, [budget]));
    // She deletes the letter, and the answer that was kept is shown again, without a request.
    model.type("secret");
    answer("secret");
    texts.found([aHit(secret)]);
    expect(drawn()).toEqual([]);
  });

  it("leaves the list, whoever found it", () => {
    const pages = [budget, plan, minutes];
    const { model, answer, texts, drawn } = searching(lists({}, pages));
    model.type("budget");
    answer("budget", budget);
    texts.found([aHit(minutes), aHit(ledger)]);
    expect(drawn()).toEqual(["pages:01", "pages:0b", "pages:0c"]);
    model.setLists(lists({}, [plan]));
    // Minutes was in the tree and is gone. Ledger never was: the tree is not all the server knows.
    expect(drawn()).toEqual(["pages:0c"]);
  });
});
