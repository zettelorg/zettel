import type {
  CommentAuthor,
  Inline,
  NamedInComments,
  Notification,
  NotificationAbout,
  Person,
  ThreadId,
} from "@/api/types";

/** Whoever wrote a comment and is no longer in the workspace. */
const LEFT = "Somebody who left";

const personOf = (person: Person | null): string => person?.display_name ?? LEFT;

const authorOf = (by: CommentAuthor): string => personOf(by.kind === "person" ? by.person : null);

/** Who did what: "Ben" and "answered on", before the name of the page. */
export function happened(about: NotificationAbout): { who: string; did: string } {
  switch (about.kind) {
    case "page_mention":
      return { who: personOf(about.by), did: "mentioned you on" };
    case "comment_mention":
      return { who: authorOf(about.comment.by), did: "mentioned you on" };
    case "reply":
      return { who: authorOf(about.comment.by), did: "answered on" };
    case "page_comment":
      return { who: authorOf(about.comment.by), did: "commented on" };
  }
}

/** The thread that a notification is about, or `null` for something in the text of the page. */
export const threadOf = ({ about }: Notification): ThreadId | null =>
  about.kind === "page_mention" ? null : about.thread_id;

function pieceIn(piece: Inline, { people, pages }: NamedInComments): string {
  switch (piece.type) {
    case "text":
      return piece.text;
    case "line_break":
      return " ";
    case "mention": {
      const named = people.find(({ user_id }) => user_id === piece.user_id);
      return `@${named?.display_name ?? "somebody"}`;
    }
    case "page_link": {
      const named = pages.find(({ page_id }) => page_id === piece.page_id);
      return named === undefined ? "Page" : named.title || "Untitled";
    }
  }
}

/**
 * What the comment says, as plain text: the line of the list is one link, and nothing in it can
 * lead anywhere else. `null` for something that is not a comment.
 */
export function saidIn(about: NotificationAbout, named: NamedInComments): string | null {
  if (about.kind === "page_mention") return null;
  const { said } = about.comment;
  if (said.kind === "unreadable") return "This comment cannot be read by this version of Zettel.";
  return said.text.map((piece) => pieceIn(piece, named)).join("");
}
