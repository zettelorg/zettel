import type { JSONContent } from "@tiptap/core";

import { onErase } from "@/lib/erasers";
import { readStored, writeStored } from "@/lib/storage";

/**
 * The words of a comment that is not sent yet, kept in this browser for the place they were
 * written at: the page for a new comment, the thread for an answer, the comment for a change to
 * it. They are there again when the field is opened again, also after a reload, and are gone with
 * everything else of the person at sign-out (`writeStored`).
 *
 * Where the browser keeps nothing, because its storage is blocked or full, they are kept as long
 * as the app is open: a comment that the server refuses must not take its words along.
 *
 * They are kept as the editor has them, and whoever reads them holds them against the editor's
 * own rules first: another version of the app may have written them.
 */

const nameOf = (place: string): string => `comment-draft:${place}`;

/** What the browser did not keep, by its name. */
const unkept = new Map<string, string>();
const forget = () => unkept.clear();

const read = (place: string): string | null =>
  unkept.get(nameOf(place)) ?? readStored(nameOf(place));

/** What is kept for the place, as it was written down. `null` without anything. */
export function keptDraft(place: string): unknown {
  const raw = read(place);
  if (raw === null) return null;
  try {
    const kept: unknown = JSON.parse(raw);
    return kept;
  } catch {
    return null;
  }
}

/** Keeps the words, or forgets them with `null`. */
export function keepDraft(place: string, words: JSONContent | null): void {
  const name = nameOf(place);
  const raw = words === null ? null : JSON.stringify(words);
  writeStored(name, raw);
  if (raw === null || readStored(name) === raw) {
    unkept.delete(name);
    return;
  }
  unkept.set(name, raw);
  onErase(forget);
}

/** The words were sent, and the server has them: they are kept here no longer. */
export function dropCommentDraft(place: string): void {
  keepDraft(place, null);
}

/** Whether words are waiting at the place. */
export const hasCommentDraft = (place: string): boolean => read(place) !== null;
