import { nameOf, nameOrLeft, plainLine, UNREADABLE_COMMENT } from "@/api/comment-words";
import type { NamedInComments, Notification, NotificationAbout, ThreadId } from "@/api/types";

/** Who did what: "Ben" and "answered on", before the name of the page. */
export function happened(about: NotificationAbout): { who: string; did: string } {
  switch (about.kind) {
    case "page_mention":
      return { who: nameOrLeft(about.by), did: "mentioned you on" };
    case "comment_mention":
      return { who: nameOf(about.comment.by), did: "mentioned you on" };
    case "reply":
      return { who: nameOf(about.comment.by), did: "answered on" };
    case "page_comment":
      return { who: nameOf(about.comment.by), did: "commented on" };
  }
}

/** The thread that a notification is about, or `null` for something in the text of the page. */
export const threadOf = ({ about }: Notification): ThreadId | null =>
  about.kind === "page_mention" ? null : about.thread_id;

/**
 * What the comment says, as plain text: the line of the list is one link, and nothing in it can
 * lead anywhere else. `null` for something that is not a comment.
 */
export function saidIn(
  about: NotificationAbout,
  { people, pages }: NamedInComments,
): string | null {
  if (about.kind === "page_mention") return null;
  const { said } = about.comment;
  if (said.kind === "unreadable") return UNREADABLE_COMMENT;
  return plainLine(said.text, {
    person: (id) => people.find(({ user_id }) => user_id === id)?.display_name ?? null,
    page: (id) => pages.find(({ page_id }) => page_id === id)?.title ?? null,
  });
}
