import * as Y from "yjs";

import { parseId } from "@/api/boundary";
import type { PageId } from "@/api/types";
import { draftsOf, dropDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";
import { fetched } from "@/lib/fetched-code";
import { storedPerson } from "@/lib/storage";
import { whenWindowGoes } from "@/lib/window-goes";

import { bodyOf } from "../collab/body";
import { type Lazy, lazily } from "../ui/lazy";
import { board } from "./board";
import { wholeText } from "./copy-offer";
import type * as KeptBefore from "./kept-before";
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

const nameOf = (page: PageId) => `text-draft:${page}` as const;

/** What stands in a list that was written down, whatever each of it is. */
const items = (kept: unknown): unknown[] => (Array.isArray(kept) ? kept : []);

/**
 * What tells which of the kept words did not arrive (`kept-before.ts`): a file of its own, because a
 * page is seldom loaded with any. Until it has come they stay kept, and it is asked for again.
 */
type Before = Pick<typeof KeptBefore, "missingOf">;
export type LazyBefore = Lazy<Before>;
const sharedBefore = lazily<Before>(fetched(() => import("./kept-before")));

/** Whose words these are: `null` for somebody whose name the browser does not keep. */
interface Writer {
  person: string | null;
}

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
  private readonly before: LazyBefore;
  /** Not known before the first page is open. */
  private writer: Writer | null = null;
  /** What was kept before this tab was loaded and is not compared or shown yet, as it was written down. */
  private readonly waiting = new Map<PageId, readonly unknown[]>();
  /** Whether a page that has not come by now is waited for no longer. */
  private isLate = false;
  /** What is written down of each page. */
  private readonly kept = new Map<PageId, string>();
  private keeping: ReturnType<typeof setTimeout> | undefined;
  private readonly comparing: ReturnType<typeof setTimeout> | undefined;
  private readonly stop = new AbortController();

  constructor(pages: OpenPages, before: LazyBefore = sharedBefore) {
    this.pages = pages;
    this.before = before;
    this.readBack();
    const { signal } = this.stop;
    whenWindowGoes(() => this.keep(), signal);
    const unsubscribe = board.subscribe(() => this.look());
    signal.addEventListener("abort", unsubscribe);
    // A page that is not opened, or that does not come, holds nothing up.
    if (this.waiting.size === 0) return;
    signal.addEventListener(
      "abort",
      before.whenHere(() => this.look()),
    );
    before.demand();
    this.comparing = setTimeout(() => {
      this.isLate = true;
      this.look();
    }, COMPARE_MS);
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
      const words = items(partOf(kept, "words"));
      if (words.length > 0 && partOf(kept, "by") === person) this.waiting.set(page, words);
    }
    if (this.waiting.size > 0) this.writer = { person };
  }

  /** Something may have changed: words to compare with their page, or words to keep. */
  look(): void {
    this.writer ??= { person: storedPerson() };
    this.compare();
    this.keeping ??= setTimeout(() => {
      this.keeping = undefined;
      this.keep();
      if (this.kept.size > 0) this.look();
    }, KEEP_EVERY_MS);
  }

  /** Shows what did not arrive of the words that waited for their page, or for the code that tells. */
  private compare(): void {
    if (this.waiting.size === 0) return;
    const before = this.before.here();
    if (before === null) {
      this.before.demand();
      return;
    }
    // An offer has the board look here again, so this goes over what still waits then.
    for (const [page, words] of this.waiting) {
      const now = this.pages.read(page);
      if (now.is === "coming" && !this.isLate) continue;
      this.waiting.delete(page);
      const lines = before.missingOf(words, now);
      if (lines.length === 0) continue;
      // From here on they are kept as every offer is.
      const text = lines.join("\n");
      board.offer({ page, document: NO_DOCUMENT, why: "reloaded", text, others: 0 });
    }
  }

  /** Writes down what is not stored now, and forgets what is by now or was put away. */
  keep(): void {
    const { writer } = this;
    if (writer === null) return;
    const owner = storedPerson();
    // The browser is somebody else's. A note that is missing says nothing: storage can be blocked.
    if (owner !== null && owner !== writer.person) return;
    const now = new Map(this.waiting);
    for (const { page, words } of this.pages.words())
      now.set(page, [...(now.get(page) ?? []), words]);
    for (const page of this.kept.keys()) if (!now.has(page)) this.drop(page);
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
    for (const page of this.kept.keys()) this.drop(page);
  }
}
