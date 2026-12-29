import type { JSONContent } from "@tiptap/core";

import { readStored, writeStored } from "@/lib/storage";

/**
 * The words of a comment that is not sent yet, kept in this browser for the place they were
 * written at: the page for a new comment, the thread for an answer, the comment for a change to
 * it. They are there again when the field is opened again, also after a reload, and are gone with
 * everything else of the person at sign-out (`writeStored`).
 *
 * They are kept as the editor has them, and whoever reads them holds them against the editor's
 * own rules first: another version of the app may have written them.
 */

const nameOf = (place: string): string => `comment-draft:${place}`;

/** What is kept for the place, as it was written down. `null` without anything. */
export function keptDraft(place: string): unknown {
  const raw = readStored(nameOf(place));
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
  writeStored(nameOf(place), words === null ? null : JSON.stringify(words));
}

/** The words were sent, and the server has them: they are kept here no longer. */
export function dropCommentDraft(place: string): void {
  keepDraft(place, null);
}

/** Whether words are waiting at the place. */
export const hasCommentDraft = (place: string): boolean => readStored(nameOf(place)) !== null;
