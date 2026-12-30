import type { CommentAuthor, Thread, ThreadAnchor, ThreadState } from "@/api/types";
import { programName } from "@/features/history";

/** Whoever wrote a comment and is no longer in the workspace. */
export const SOMEBODY_WHO_LEFT = "Somebody who left";

/** The name of who wrote a comment, without the program that wrote it for them. */
export const nameOf = (by: CommentAuthor): string =>
  by.kind === "person" ? by.person.display_name : SOMEBODY_WHO_LEFT;

/** " through Claude" for what a program wrote with somebody's token, as the history says it. */
export const throughOf = (by: CommentAuthor): string =>
  by.kind === "person" && by.through !== null ? ` through ${programName(by.through)}` : "";

/** What a thread is about, in the words under which it is listed. `null` for the page as a whole. */
export function aboutWords(anchor: ThreadAnchor): { lead: string; quote: string | null } | null {
  switch (anchor.kind) {
    case "page":
      return null;
    case "text":
      return anchor.quote === null ? { lead: "on text of the page", quote: null } : onQuote(anchor);
    case "detached":
      return anchor.quote === null
        ? { lead: "on text that was removed", quote: null }
        : onQuote(anchor);
  }
}

const onQuote = ({ quote }: { quote: string | null }) => ({ lead: "on:", quote });

const answersWords = (replies: number): string => {
  if (replies === 0) return "no answers";
  return replies === 1 ? "1 answer" : `${replies} answers`;
};

/** What a thread is called for a screen reader: "Comment by Ana on: next Tuesday, 2 answers, open". */
export function threadName({ first, anchor, replies, status }: Thread): string {
  const about = aboutWords(anchor);
  const on = about === null ? "on the page" : [about.lead, about.quote].filter(Boolean).join(" ");
  return `Comment by ${nameOf(first.by)} ${on}, ${answersWords(replies)}, ${status.state}`;
}

/**
 * The number on the button of the top bar. No answer of the server counts the open threads of a
 * page, so it is the number of those that were read, and says so while there are more to read.
 */
export function countWords(
  known: number,
  hasMore: boolean,
): { shown: string; said: string } | null {
  if (known === 0) return null;
  return hasMore
    ? { shown: `${known}+`, said: `Comments, more than ${known} open` }
    : { shown: String(known), said: `Comments, ${known} open` };
}

/** What a list says while it has no thread. */
export const emptyWords: Record<ThreadState, { title: string; canWrite: string; canRead: string }> =
  {
    open: {
      title: "No open comments.",
      canWrite: "Add one under the title of the page.",
      canRead: "You can read comments here.",
    },
    resolved: {
      title: "Nothing is resolved yet.",
      canWrite: "A thread that is resolved is kept here.",
      canRead: "A thread that is resolved is kept here.",
    },
  };
