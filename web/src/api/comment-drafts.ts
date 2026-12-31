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
 * when the server has the comment, and when they put it away. What was sent and what is kept are two
 * things, and so are what was shown and what is kept: somebody goes on typing, here or in another
 * tab. So whoever drops a draft has to say which words it is about, and only those words go.
 * `comment-drafts.test.ts` has the list of each file that drops one.
 */

/** The words of a comment as a field had them at one moment. */
export type WrittenWords = object;

/** What is known of a comment that is not sent, without the field that it was written in. */
export interface CommentDraft {
  place: string;
  page: PageId;
  /** The thread that it was written in, or `null` for one that was to begin a thread. */
  thread: ThreadId | null;
  text: string;
  /** What `text` was made of. */
  words: WrittenWords;
}

const nameOf = (place: string) => `comment-draft:${place}` as const;

/** The words that are kept for the place, as they were written down. `null` without any. */
export function keptCommentWords(place: string): unknown {
  const draft = keptDraft(nameOf(place));
  // The first versions kept the words alone.
  return partOf(draft, "words") ?? draft;
}

/** Keeps the words as the editor has them, or forgets them with `null`: the field was emptied. */
export function keepCommentDraft(
  { place, ...about }: Omit<CommentDraft, "words">,
  words: WrittenWords | null,
): void {
  if (words === null) dropDraft(nameOf(place));
  else keepDraft(nameOf(place), { ...about, words });
}

/**
 * The server has these words, or the person put them away: they are kept here no longer. If others
 * are kept for the place by now, those stay. Tells whether anything is kept there still.
 */
export function dropCommentDraft(place: string, words: WrittenWords): boolean {
  if (JSON.stringify(keptCommentWords(place)) === JSON.stringify(words)) dropDraft(nameOf(place));
  return hasCommentDraft(place);
}

/** Whether words are waiting at the place. */
export const hasCommentDraft = (place: string): boolean => hasDraft(nameOf(place));

/** Every comment that was written on a page and not sent, in the order of their places. */
export const commentDraftsOf = (page: PageId): CommentDraft[] =>
  draftsOf("comment-draft")
    .sort()
    .flatMap((place) => {
      const draft = keptDraft(nameOf(place));
      const [thread, text, words] = ["thread", "text", "words"].map((name) => partOf(draft, name));
      if (partOf(draft, "page") !== page || typeof text !== "string") return [];
      if (typeof words !== "object" || words === null) return [];
      const id = typeof thread === "string" ? parseId("ThreadId", thread) : null;
      return [{ place, page, thread: id, text, words }];
    });
