import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import type { PageId } from "@/api/types";
import { hasDraft, keepDraft, keptDraft } from "@/lib/drafts";
import { PERSON, writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";
import { whenTestEnds } from "@/test/rest";

import { bodyOf } from "../collab/body";
import { lazily } from "../ui/lazy";
import { board } from "./board";
import { unsentLinesIn, wholeText } from "./copy-offer";
import { missingOf, missingOn } from "./kept-before";
import { COMPARE_MS, KEEP_EVERY_MS, KeptText, type LazyBefore, type PageNow } from "./kept-text";
import type { WordsToKeep } from "./work";

const page = testId("PageId", 1);
const KEPT = `text-draft:${page}` as const;
const MILK: WordsToKeep = {
  are: "sending",
  client: 7,
  first: 3,
  lines: [{ text: "Milk", until: 7 }],
};

/** The code that compares, which has come already but where a test says otherwise. */
const here = lazily(() => Promise.resolve({ missingOf }));
beforeAll(() => here.demand());

/** Pages as the test says they are, and the offers that are on screen, which the pool counts too. */
function pages() {
  const now: { words: { page: PageId; words: WordsToKeep }[]; reads: PageNow } = {
    words: [],
    reads: { is: "coming" },
  };
  const make = (before: LazyBefore = here) => {
    const kept = new KeptText(
      {
        words: () => [
          ...now.words,
          ...board.offers().map((offer) => ({
            page: offer.page,
            words: { are: "given_up", text: offer.text } as const,
          })),
        ],
        read: () => now.reads,
      },
      before,
    );
    whenTestEnds(() => kept.end());
    return kept;
  };
  return { now, make };
}

/** A page that has everything of client 7 below `clock`. */
const stored = (clock: number, text = ""): PageNow => ({
  is: "there",
  storedOf: (client) => (client === 7 ? clock : 0),
  text: () => text,
});

beforeEach(() => {
  vi.useFakeTimers();
  writeStored(PERSON, "ana");
});

afterEach(() => {
  board.erase();
  vi.useRealTimers();
});

describe("the words of a page that are not stored", () => {
  it("are written down while there are any, and forgotten once they are stored", () => {
    const { now, make } = pages();
    make().look();
    now.words = [{ page, words: MILK }];
    vi.advanceTimersByTime(KEEP_EVERY_MS);
    expect(keptDraft(KEPT)).toEqual({ by: "ana", words: [MILK] });
    // Nothing tells of the words that follow while the page is unsaved: they are looked for.
    const more = { ...MILK, lines: [{ text: "Milk and bread", until: 17 }] };
    now.words = [{ page, words: more }];
    vi.advanceTimersByTime(KEEP_EVERY_MS);
    expect(keptDraft(KEPT)).toEqual({ by: "ana", words: [more] });
    now.words = [];
    vi.advanceTimersByTime(KEEP_EVERY_MS);
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("are written down in the moment the window goes, and not again while they are the same", () => {
    const { now, make } = pages();
    make().look();
    now.words = [{ page, words: MILK }];
    window.dispatchEvent(new Event("pagehide"));
    expect(keptDraft(KEPT)).toEqual({ by: "ana", words: [MILK] });
    const written = vi.spyOn(Storage.prototype, "setItem");
    window.dispatchEvent(new Event("pagehide"));
    expect(written).not.toHaveBeenCalled();
    written.mockRestore();
  });

  it("are never written down in the name of somebody who has the browser by now", () => {
    const { now, make } = pages();
    const kept = make();
    // Ana's page is open. Ben signs in in another tab, and Back brings her page out of memory.
    kept.look();
    now.words = [{ page, words: MILK }];
    writeStored(PERSON, "ben");
    window.dispatchEvent(new Event("pagehide"));
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("are not shown to somebody else", () => {
    keepDraft(KEPT, { by: "ben", words: [MILK] });
    pages().make();
    vi.advanceTimersByTime(COMPARE_MS);
    expect(board.offers()).toEqual([]);
  });

  it("are shown for copying when their page does not come, and kept until that is closed", () => {
    keepDraft(KEPT, { by: "ana", words: [MILK] });
    const { make } = pages();
    const kept = make();
    vi.advanceTimersByTime(COMPARE_MS);
    expect(board.offers()).toMatchObject([{ page, why: "reloaded", text: "Milk" }]);
    kept.keep();
    expect(hasDraft(KEPT)).toBe(true);
    const [offer] = board.offers();
    if (offer !== undefined) board.closeOffer(offer.id);
    kept.keep();
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("are shown once for each page, although every offer has the board look again", () => {
    const other = testId("PageId", 2);
    keepDraft(KEPT, { by: "ana", words: [MILK] });
    keepDraft(`text-draft:${other}`, { by: "ana", words: [MILK] });
    const shown = vi.spyOn(board, "offer");
    pages().make();
    vi.advanceTimersByTime(COMPARE_MS);
    expect(shown.mock.calls.map(([offer]) => offer.page).toSorted()).toEqual([page, other]);
  });

  it("are shown at once when their page has stopped", () => {
    keepDraft(KEPT, { by: "ana", words: [MILK] });
    const { now, make } = pages();
    const kept = make();
    now.reads = { is: "stopped" };
    kept.look();
    expect(board.offers()).toHaveLength(1);
  });

  it("are shown nowhere when their page has them", () => {
    keepDraft(KEPT, { by: "ana", words: [MILK] });
    const { now, make } = pages();
    now.reads = stored(7);
    const kept = make();
    kept.look();
    kept.keep();
    expect(board.offers()).toEqual([]);
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("are nothing when something else wrote them", () => {
    keepDraft(KEPT, { by: "ana", words: [{ are: "sending", client: "7" }, "Milk", null] });
    pages().make();
    vi.advanceTimersByTime(COMPARE_MS);
    expect(board.offers()).toEqual([]);
  });

  it("stay kept while the code that compares them does not come, and are shown once it has", async () => {
    keepDraft(KEPT, { by: "ana", words: [MILK] });
    let isAway = true;
    const load = vi.fn(() =>
      isAway ? Promise.reject(new TypeError("Failed to fetch")) : Promise.resolve({ missingOf }),
    );
    const kept = pages().make(lazily(load));
    await vi.advanceTimersByTimeAsync(COMPARE_MS);
    expect(board.offers()).toEqual([]);
    window.dispatchEvent(new Event("pagehide"));
    expect(keptDraft(KEPT)).toEqual({ by: "ana", words: [MILK] });
    // It is asked for again by itself, for as long as there are words that wait for it.
    isAway = false;
    await vi.advanceTimersByTimeAsync(KEEP_EVERY_MS);
    expect(board.offers()).toMatchObject([{ page, why: "reloaded", text: "Milk" }]);
    kept.keep();
    expect(hasDraft(KEPT)).toBe(true);
    const asked = load.mock.calls.length;
    await vi.advanceTimersByTimeAsync(COMPARE_MS);
    expect(load).toHaveBeenCalledTimes(asked);
  });

  it("are shown to nobody when the code comes after the person has gone", async () => {
    keepDraft(KEPT, { by: "ana", words: [MILK] });
    const kept = pages().make(lazily(() => Promise.resolve({ missingOf })));
    kept.end();
    await vi.advanceTimersByTimeAsync(COMPARE_MS);
    expect(board.offers()).toEqual([]);
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("are gone with the person", () => {
    const { now, make } = pages();
    const kept = make();
    kept.look();
    now.words = [{ page, words: MILK }];
    kept.keep();
    kept.end();
    expect(hasDraft(KEPT)).toBe(false);
    window.dispatchEvent(new Event("pagehide"));
    expect(hasDraft(KEPT)).toBe(false);
  });
});

describe("what did not arrive", () => {
  /** Ana's document with one stored line, and what the server has of it. */
  function writing() {
    const doc = new Y.Doc();
    doc.clientID = 7;
    const updates: Uint8Array[] = [];
    const line = (text: string) => {
      const block = new Y.XmlElement("textBlock");
      const inside = new Y.XmlText();
      inside.insert(0, text);
      block.insert(0, [inside]);
      bodyOf(doc).push([block]);
      return inside;
    };
    const first = line("Buy milk");
    const server = new Y.Doc();
    Y.applyUpdate(server, Y.encodeStateAsUpdate(doc));
    doc.on("update", (update: Uint8Array) => updates.push(update));
    /** What the words come to when the server has the first `count` of her changes. */
    const missing = (count: number) => {
      const lines = unsentLinesIn(bodyOf(doc), updates);
      if (lines === null) throw new Error("nothing was typed");
      for (const update of updates.slice(0, count)) Y.applyUpdate(server, update);
      const now = {
        is: "there",
        storedOf: (client: number) =>
          Y.decodeStateVector(Y.encodeStateVector(server)).get(client) ?? 0,
        text: () => wholeText(bodyOf(server)),
      } as const;
      return missingOn(now, { are: "sending", ...lines });
    };
    return { doc, first, line, missing };
  }

  it("is nothing when the server has it all, also a short word at the end of a line", () => {
    const { first, missing } = writing();
    first.insert(8, " now");
    expect(missing(1)).toEqual([]);
  });

  it("is a line that did not arrive, although the page has another one that reads the same", () => {
    const { line, missing } = writing();
    line("Buy milk");
    expect(missing(0)).toEqual(["Buy milk"]);
  });

  it("is the later of two lines when only the first one arrived", () => {
    const { line, missing } = writing();
    line("Bread");
    line("Call Ben");
    expect(missing(1)).toEqual(["Call Ben"]);
  });

  it("is a file only when its block did not arrive", () => {
    const attach = ({ doc }: ReturnType<typeof writing>) => {
      const file = new Y.XmlElement("file");
      file.setAttribute("name", "plan.pdf");
      bodyOf(doc).push([file]);
    };
    const gone = writing();
    attach(gone);
    expect(gone.missing(0)).toEqual(["File: plan.pdf"]);
    const there = writing();
    attach(there);
    expect(there.missing(1)).toEqual([]);
  });

  it("is looked for by its text when the page was started over, each line as often as it was typed", () => {
    const words: WordsToKeep = {
      ...MILK,
      first: 40,
      lines: [
        { text: "Milk", until: 44 },
        { text: "Milk", until: 48 },
        { text: "Bread", until: 53 },
      ],
    };
    const now = stored(0, "Bread\nMilk");
    if (now.is === "there") expect(missingOn(now, words)).toEqual(["Milk"]);
  });
});
