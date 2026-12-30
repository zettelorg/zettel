import type { JSONContent } from "@tiptap/core";

import { dropDraft, hasDraft, keepDraft as keep, keptDraft as kept } from "@/lib/drafts";

/**
 * The words of a comment that is not sent yet, kept (`lib/drafts.ts`) for the place they were
 * written at: the page for a new comment, the thread for an answer, the comment for a change to
 * it. They are there again when the field is opened again, also after a reload.
 *
 * They are kept as the editor has them, and whoever reads them holds them against the editor's
 * own rules first: another version of the app may have written them.
 */

const nameOf = (place: string) => `comment-draft:${place}` as const;

/** What is kept for the place, as it was written down. `null` without anything. */
export const keptDraft = (place: string): unknown => kept(nameOf(place));

/** Keeps the words, or forgets them with `null`. */
export function keepDraft(place: string, words: JSONContent | null): void {
  if (words === null) dropDraft(nameOf(place));
  else keep(nameOf(place), words);
}

/** The words were sent, and the server has them: they are kept here no longer. */
export const dropCommentDraft = (place: string): void => dropDraft(nameOf(place));

/** Whether words are waiting at the place. */
export const hasCommentDraft = (place: string): boolean => hasDraft(nameOf(place));
