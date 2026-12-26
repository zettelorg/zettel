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

  it("is gone when somebody else is at the browser", () => {
    board.offer(offer());
    board.erase();
    expect(board.offers()).toEqual([]);
  });
});

describe("the question before the pages are closed", () => {
  it("is answered once, by whoever decides", async () => {
    const asked = board.askToLeave([{ page, text: "words", others: 0 }]);
    expect(board.leaving()?.unsent).toHaveLength(1);
    board.leaving()?.decide(true);
    expect(await asked).toBe(true);
    expect(board.leaving()).toBeNull();
  });

  it("counts as staying when it is asked again, or when the person changes", async () => {
    const first = board.askToLeave([]);
    const second = board.askToLeave([]);
    expect(await first).toBe(false);
    board.erase();
    expect(await second).toBe(false);
  });
});
