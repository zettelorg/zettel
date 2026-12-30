import * as Y from "yjs";

import { parseId } from "@/api/boundary";
import type { PageId } from "@/api/types";
import { draftsOf, dropDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";
import { storedPerson } from "@/lib/storage";

import { bodyOf } from "../collab/body";
import { board } from "./board";
import { type UnsentLine, wholeText } from "./copy-offer";
import type { View } from "./view";
import type { WordsToKeep } from "./work";

/** How often what is not stored is written down, while there is something. */
export const KEEP_EVERY_MS = 2000;
/** How long the words of a page wait for that page, to be compared with it, before they are shown. */
export const COMPARE_MS = 10_000;
/** No document has this number: what is offered from before a reload is of none that is there. */
const NO_DOCUMENT = 0;

/** What is asked of the pages that are open. */
export interface OpenPages {
  /** The words of the tab that the server has not stored. */
  words: () => readonly { page: PageId; words: WordsToKeep }[];
  /** What a page can be compared with. */
  read: (page: PageId) => PageNow;
}

/** A page, as far as the words that were kept of it are compared with it. */
export type PageNow =
  /** It is not open, or its text is not there yet. */
  | { is: "coming" }
  /** It has come to its end, and will not say any more what is on it. */
  | { is: "stopped" }
  | {
      is: "there";
      /** Everything that `client` wrote below this clock is on the page or was on it. */
      storedOf: (client: number) => number;
      text: () => string;
    };

/** Reads a page that is open, or `null` for one that is not. */
export function readPage(view: Pick<View, "phase" | "body"> | null): PageNow {
  if (view?.phase.is === "stopped") return { is: "stopped" };
  if (view?.phase.is !== "live" || view.body === null) return { is: "coming" };
  const { doc } = view.body;
  return {
    is: "there",
    storedOf: (client) => Y.decodeStateVector(Y.encodeStateVector(doc)).get(client) ?? 0,
    text: () => wholeText(bodyOf(doc)),
  };
}

const linesOf = (text: string): string[] => text.split("\n").filter((line) => line.trim() !== "");

/** The lines that the page does not have as a line of its own. Two of one kind need two. */
function notOn(page: string, lines: readonly UnsentLine[]): string[] {
  const there = linesOf(page).map((line) => line.trim());
  return lines.flatMap(({ text }) => {
    const at = there.indexOf(text.trim());
    if (at < 0) return [text];
    there.splice(at, 1);
    return [];
  });
}

/**
 * Which of the words did not arrive, by the page as it is now. The server has a change of a client
 * if it has everything of that client up to there: the same rule as `Unsettled.dropCovered`.
 *
 * Only when the page has less of the client than was stored already is it another document, which
 * was started over: its clocks say nothing about this client then, and the lines are looked for.
 */
export function missingOn(
  page: Extract<PageNow, { is: "there" }>,
  words: WordsToKeep,
): readonly string[] {
  if (words.are === "given_up") return linesOf(words.text);
  const { client, first, lines } = words;
  const stored = page.storedOf(client);
  if (stored < first) return notOn(page.text(), lines);
  return lines.flatMap(({ text, until }) => (until > stored ? [text] : []));
}

/** All the words, for a page that does not say what of them it has. */
const allOf = (words: WordsToKeep): readonly string[] =>
  words.are === "given_up" ? linesOf(words.text) : words.lines.map(({ text }) => text);

const nameOf = (page: PageId) => `text-draft:${page}` as const;

const items = (kept: unknown): unknown[] => (Array.isArray(kept) ? kept : []);
const clockIn = (value: unknown): number | null =>
  typeof value === "number" && Number.isSafeInteger(value) ? value : null;

/** Words as they were written down, read as nothing more than text that anybody can have edited. */
function wordsFrom(kept: unknown): WordsToKeep[] {
  const [are, text] = [partOf(kept, "are"), partOf(kept, "text")];
  if (are === "given_up") return typeof text === "string" ? [{ are, text }] : [];
  const [client, first] = [clockIn(partOf(kept, "client")), clockIn(partOf(kept, "first"))];
  if (are !== "sending" || client === null || first === null) return [];
  const lines = items(partOf(kept, "lines")).flatMap((line): UnsentLine[] => {
    const [said, until] = [partOf(line, "text"), clockIn(partOf(line, "until"))];
    return typeof said === "string" && until !== null ? [{ text: said, until }] : [];
  });
  return [{ are, client, first, lines }];
}

/** Whose words these are. Nobody's yet, until the first page is open. */
type Writer = { is: "unknown" } | { is: "known"; person: string | null };

/**
 * The words of the open pages that the server has not stored, written down for this tab, so that a
 * reload or a tab that dies does not take them. A document cannot go on where it was: the next one
 * is loaded from the server. So the words that did not arrive there are shown for copying, as those
 * of a document that was given up are, and stay kept until the person has closed that offer.
 *
 * They are the words of whoever opened the pages, and are written down under that name alone: a page
 * that the browser brings back out of its memory can find itself in a browser that is somebody
 * else's by now, and writes nothing there.
 *
 * Only words are kept. What was moved, deleted or formatted and is not stored is gone with the tab,
 * and the browser asks before one with unsaved work is left.
 */
export class KeptText {
  private readonly pages: OpenPages;
  private writer: Writer = { is: "unknown" };
  /** What was kept before this tab was loaded and is not compared or shown yet. */
  private readonly waiting = new Map<PageId, readonly WordsToKeep[]>();
  /** What is written down of each page. */
  private readonly kept = new Map<PageId, string>();
  private keeping: ReturnType<typeof setTimeout> | undefined;
  private readonly comparing: ReturnType<typeof setTimeout> | undefined;
  private readonly stop = new AbortController();

  constructor(pages: OpenPages) {
    this.pages = pages;
    this.readBack();
    const { signal } = this.stop;
    window.addEventListener("pagehide", () => this.keep(), { signal });
    document.addEventListener(
      "visibilitychange",
      () => {
        if (document.visibilityState === "hidden") this.keep();
      },
      { signal },
    );
    const unsubscribe = board.subscribe(() => this.look());
    signal.addEventListener("abort", unsubscribe);
    // A page that is not opened, or that does not come, holds nothing up.
    if (this.waiting.size > 0) this.comparing = setTimeout(() => this.showAll(), COMPARE_MS);
  }

  /** What this person's tab has kept. The words of anybody else are not read. */
  private readBack(): void {
    const person = storedPerson();
    for (const id of draftsOf("text-draft")) {
      const page = parseId("PageId", id);
      if (page === null) continue;
      const kept = keptDraft(nameOf(page));
      // It is there, whatever it is: written over, or dropped, by the next look at the pages.
      this.kept.set(page, "");
      const words = items(partOf(kept, "words")).flatMap(wordsFrom);
      if (words.length > 0 && partOf(kept, "by") === person) this.waiting.set(page, words);
    }
    if (this.waiting.size > 0) this.writer = { is: "known", person };
  }

  /** Something may have changed: words to compare with their page, or words to keep. */
  look(): void {
    if (this.writer.is === "unknown") this.writer = { is: "known", person: storedPerson() };
    for (const [page, words] of [...this.waiting]) this.compare(page, words);
    this.keeping ??= setTimeout(() => {
      this.keeping = undefined;
      this.keep();
      if (this.kept.size > 0) this.look();
    }, KEEP_EVERY_MS);
  }

  private compare(page: PageId, words: readonly WordsToKeep[]): void {
    const now = this.pages.read(page);
    switch (now.is) {
      case "coming":
        return;
      case "stopped":
        this.show(page, words.flatMap(allOf));
        return;
      case "there":
        this.show(
          page,
          words.flatMap((one) => missingOn(now, one)),
        );
    }
  }

  /** The lines are shown, if there are any, and from then on they are kept as an offer is. */
  private show(page: PageId, lines: readonly string[]): void {
    this.waiting.delete(page);
    if (lines.length === 0) return;
    const text = lines.join("\n");
    board.offer({ page, document: NO_DOCUMENT, why: "reloaded", text, others: 0 });
  }

  private showAll(): void {
    for (const [page, words] of [...this.waiting]) this.show(page, words.flatMap(allOf));
  }

  /** Writes down what is not stored now, and forgets what is by now or was put away. */
  keep(): void {
    const { writer } = this;
    if (writer.is === "unknown") return;
    const owner = storedPerson();
    // The browser is somebody else's. A note that is missing says nothing: storage can be blocked.
    if (owner !== null && owner !== writer.person) return;
    const now = new Map<PageId, WordsToKeep[]>();
    for (const [page, words] of this.waiting) now.set(page, [...words]);
    for (const { page, words } of this.pages.words())
      now.set(page, [...(now.get(page) ?? []), words]);
    for (const page of [...this.kept.keys()]) if (!now.has(page)) this.drop(page);
    for (const [page, words] of now) {
      const text = JSON.stringify(words);
      if (this.kept.get(page) === text) continue;
      this.kept.set(page, text);
      keepDraft(nameOf(page), { by: writer.person, words });
    }
  }

  private drop(page: PageId): void {
    this.kept.delete(page);
    dropDraft(nameOf(page));
  }

  /** The person at this browser changes: nothing of the last one is kept or shown. */
  end(): void {
    this.stop.abort();
    clearTimeout(this.keeping);
    clearTimeout(this.comparing);
    this.waiting.clear();
    for (const page of [...this.kept.keys()]) this.drop(page);
  }
}
