import { nameOf, plainLine, UNREADABLE_COMMENT } from "@/api/comment-words";
import type { NamedInComments, Notification, NotificationAbout } from "@/api/types";
import { throughOf } from "@/features/history";
import { mentionHash, threadHash } from "@/features/tree";

const DID = {
  page_mention: "mentioned you on",
  comment_mention: "mentioned you on",
  reply: "answered on",
  page_comment: "commented on",
} as const satisfies Record<NotificationAbout["kind"], string>;

/** Who did what, and with which program: "Ben", " through Claude" and "answered on", before the name of the page. */
export function happened(about: NotificationAbout): { who: string; through: string; did: string } {
  const by = about.kind === "page_mention" ? about.by : about.comment.by;
  return { who: nameOf(by), through: throughOf(by), did: DID[about.kind] };
}

/** Where on the page it is, as the address of the page says it: a thread, or the mention in the text. */
export const placeOf = ({ about }: Notification): string =>
  about.kind === "page_mention" ? mentionHash(about.mention_id) : threadHash(about.thread_id);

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
