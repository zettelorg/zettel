import { afterEach, describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";

import { board } from "./board";
import type { CopyOffer } from "./copy-offer";

const page = testId("PageId", 1);
const other = testId("PageId", 2);

const offer = (changes: Partial<Omit<CopyOffer, "id">> = {}): Omit<CopyOffer, "id"> => ({
  page,
  document: 7,
  why: "refused",
  text: "words",
  others: 0,
  ...changes,
});

afterEach(() => board.erase());

describe("what a page says", () => {
  it("is that it is opening, for a page that is not open", () => {
    expect(board.news(page)).toEqual({ save: { is: "opening" }, present: [] });
  });

  it("is told once: the same words again draw nothing again", () => {
    const heard = vi.fn();
    const stop = board.subscribe(heard);
    board.tell(page, { save: { is: "saved" }, present: [] });
    const first = board.news(page);
    const present = first.present;
    board.tell(page, { save: { is: "saved" }, present });
    expect(heard).toHaveBeenCalledTimes(1);
    expect(board.news(page)).toBe(first);
    board.tell(page, { save: { is: "saving" }, present });
    expect(heard).toHaveBeenCalledTimes(2);
    stop();
  });

  it("is told anew when the words that were not saved are other words", () => {
    const heard = vi.fn();
    const stop = board.subscribe(heard);
    const stopped = (text: string) =>
      ({ is: "stopped", why: "refused", unsent: { text, others: 0 } }) as const;
    board.tell(page, { save: stopped("a"), present: [] });
    board.tell(page, { save: stopped("a"), present: board.news(page).present });
    expect(heard).toHaveBeenCalledTimes(1);
    board.tell(page, { save: stopped("ab"), present: board.news(page).present });
    expect(heard).toHaveBeenCalledTimes(2);
    stop();
  });

  it("is forgotten with the page", () => {
    board.tell(page, { save: { is: "saved" }, present: [] });
    board.forget(page);
    expect(board.news(page).save).toEqual({ is: "opening" });
  });
});

describe("text for copying", () => {
  it("stays until it is closed, oldest first", () => {
    board.offer(offer());
    board.offer(offer({ page: other, text: "more" }));
    expect(board.offers().map(({ text }) => text)).toEqual(["words", "more"]);
    board.closeOffer(board.offers()[0]?.id ?? 0);
    expect(board.offers().map(({ text }) => text)).toEqual(["more"]);
  });

  it("is shown once for a document, with the last reason and all of its text", () => {
    board.offer(offer());
    board.offer(offer({ why: "forbidden", text: "words and more" }));
    expect(board.offers().map(({ why, text }) => [why, text])).toEqual([
      ["forbidden", "words and more"],
    ]);
  });

  it("is never replaced by the offer of another document of the same page", () => {
    board.offer(offer({ why: "started_over" }));
    board.offer(offer({ document: 8, text: "typed later" }));
    expect(board.offers().map(({ text }) => text)).toEqual(["words", "typed later"]);
  });

  it("goes by itself when the text was stored after all, if the tab still had it", () => {
    board.offer(offer({ why: "refused" }));
    board.offer(offer({ why: "started_over", document: 6 }));
    board.offer(offer({ why: "refused", page: other }));
    board.stored(page, 7);
    expect(board.offers().map(({ why, page: of }) => [why, of])).toEqual([
      ["started_over", page],
      ["refused", other],
    ]);
    // Text of a document that was given up is nowhere else: it stays, whatever is stored later.
    board.stored(page, 6);
    expect(board.offers()).toHaveLength(2);
  });

  it("stays closed once the person has put it away, until its document has other words unsent", () => {
    board.offer(offer());
    board.closeOffer(board.offers()[0]?.id ?? 0);
    expect(board.putAway(page, 7)).toBe("refused");
    // The document says the same again, as it does with every change around it.
    board.offer(offer());
    expect(board.offers()).toEqual([]);
    board.offer(offer({ text: "words and more" }));
    expect(board.offers().map(({ text }) => text)).toEqual(["words and more"]);
    expect(board.putAway(page, 7)).toBeNull();
  });

  it("is open again for another reason, though the words are the same: it promises something else", () => {
    board.offer(offer({ why: "signed_out" }));
    board.closeOffer(board.offers()[0]?.id ?? 0);
    board.offer(offer({ why: "other_schema" }));
    expect(board.offers().map(({ why }) => why)).toEqual(["other_schema"]);
    expect(board.putAway(page, 7)).toBeNull();
  });

  it("is open again when only the number of changes without words is another", () => {
    board.offer(offer());
    board.closeOffer(board.offers()[0]?.id ?? 0);
    board.offer(offer({ others: 1 }));
    expect(board.offers().map(({ others }) => others)).toEqual([1]);
  });

  it("is the same offer, and not a new one, while it says the same", () => {
    board.offer(offer());
    const [first] = board.offers();
    board.offer(offer());
    expect(board.offers()[0]).toBe(first);
  });

  it("never has fewer words than the one it takes the place of, when those are nowhere else", () => {
    board.offer(offer({ why: "started_over", text: "first words\nmore" }));
    // As after a line was only moved: nothing new to show for it.
    board.offer(offer({ why: "started_over", text: "", others: 6 }));
    expect(board.offers()).toMatchObject([{ text: "first words\nmore", others: 6 }]);
    // What the new one has is not said twice, and what it lacks is kept.
    board.offer(offer({ why: "started_over", text: "the first words here\nlate", others: 1 }));
    expect(board.offers()).toMatchObject([{ text: "the first words here\nlate\nmore", others: 1 }]);
  });

  it("has fewer words when its document is still there and some of them were stored", () => {
    board.offer(offer({ why: "refused", text: "one\ntwo" }));
    board.offer(offer({ why: "refused", text: "two" }));
    expect(board.offers().map(({ text }) => text)).toEqual(["two"]);
  });

  it("is dropped for good when it was the only copy and the person closes it", () => {
    board.offer(offer({ why: "started_over" }));
    board.closeOffer(board.offers()[0]?.id ?? 0);
    expect(board.offers()).toEqual([]);
    expect(board.putAway(page, 7)).toBeNull();
  });

  it("is gone when somebody else is at the browser", () => {
    board.offer(offer());
    board.erase();
    expect(board.offers()).toEqual([]);
  });
});

describe("the wait before the pages are closed", () => {
  const waiting = (decide: (leave: boolean) => void) => ({
    way: "sign_out" as const,
    unsent: [{ page, text: "words", others: 0 }],
    uploads: 1,
    elsewhere: { pages: 0, uploads: 0, silent: 0 },
    waits: true,
    decide,
  });

  it("is shown as it is now, and no more when it is over", () => {
    const heard = vi.fn();
    const stop = board.subscribe(heard);
    board.setLeaving(waiting(() => undefined));
    expect(board.leaving()?.uploads).toBe(1);
    board.setLeaving(null);
    expect(board.leaving()).toBeNull();
    expect(heard).toHaveBeenCalledTimes(2);
    stop();
  });

  it("counts as staying when somebody else is at the browser", () => {
    const decide = vi.fn(() => board.setLeaving(null));
    board.setLeaving(waiting(decide));
    board.erase();
    expect(decide).toHaveBeenCalledExactlyOnceWith(false);
  });
});
