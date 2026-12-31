import { draftsOf, dropDraft, hasDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";

import { parseId } from "./boundary";
import type { PageId, ThreadId } from "./types";

/**
 * The words of a comment that is not sent yet, kept (`lib/drafts.ts`) for the place they were written
 * at: the page for a new comment, the thread for an answer, the comment for a change to it. They
 * are there again when the field is opened again, also after a reload.
 *
 * They are kept as the editor has them, and whoever reads them holds them against the editor's own
 * rules first: another version of the app may have written them. Beside them stands what they say
 * as plain text, and the page and the thread they were written at: when that is gone there is no
 * field for them, and they are shown as text, to copy.
 *
 * **What somebody typed is never dropped without their word**: it goes when the field is emptied,
 * when the server has the comment, and when they put it away. `comment-drafts.test.ts` has the list
 * of each file that drops one.
 */

/** What is known of a comment that is not sent, without the field that it was written in. */
export interface CommentDraft {
  place: string;
  page: PageId;
  /** The thread that it was written in, or `null` for one that was to begin a thread. */
  thread: ThreadId | null;
  text: string;
}

const nameOf = (place: string) => `comment-draft:${place}` as const;

/** The words that are kept for the place, as they were written down. `null` without any. */
export function keptCommentWords(place: string): unknown {
  const draft = keptDraft(nameOf(place));
  // The first versions kept the words alone.
  return partOf(draft, "words") ?? draft;
}

/** Keeps the words as the editor has them, or forgets them with `null`. */
export function keepCommentDraft({ place, ...about }: CommentDraft, words: object | null): void {
  if (words === null) dropDraft(nameOf(place));
  else keepDraft(nameOf(place), { ...about, words });
}

/** The words were sent, and the server has them: they are kept here no longer. */
export const dropCommentDraft = (place: string): void => dropDraft(nameOf(place));

/** Whether words are waiting at the place. */
export const hasCommentDraft = (place: string): boolean => hasDraft(nameOf(place));

/** Every comment that was written on a page and not sent, in the order of their places. */
export const commentDraftsOf = (page: PageId): CommentDraft[] =>
  draftsOf("comment-draft")
    .sort()
    .flatMap((place) => {
      const draft = keptDraft(nameOf(place));
      const [thread, text] = [partOf(draft, "thread"), partOf(draft, "text")];
      if (partOf(draft, "page") !== page || typeof text !== "string") return [];
      const id = typeof thread === "string" ? parseId("ThreadId", thread) : null;
      return [{ place, page, thread: id, text }];
    });
