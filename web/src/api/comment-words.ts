import type { CommentAuthor, Inline, PageId, Person, UserId } from "./types";

/**
 * What is said of a comment, wherever it is said: under its page, in the inbox, and of one that is
 * kept in this browser. The same thing has the same words in all of them.
 */

/** Whoever wrote a comment and is no longer in the workspace. */
const LEFT = "Somebody who left";

/** The name of somebody who did something, or what stands for it once they have left. */
export const nameOrLeft = (person: Person | null): string => person?.display_name ?? LEFT;

/** The name of who wrote a comment, without the program that wrote it for them. */
export const nameOf = (by: CommentAuthor): string =>
  nameOrLeft(by.kind === "person" ? by.person : null);

export const UNREADABLE_COMMENT = "This comment cannot be read by this version of Zettel.";

/** What the names in a comment are for whoever reads it, or `null` where they may not know. */
export interface NamesInLine {
  person: (id: UserId) => string | null;
  /** Its title, which can be empty. */
  page: (id: PageId) => string | null;
}

/** What a comment says as plain text, with every name as its reader sees it. */
export const plainLine = (line: readonly Inline[], { person, page }: NamesInLine): string =>
  line
    .map((piece) => {
      switch (piece.type) {
        case "text":
          return piece.text;
        case "line_break":
          return "\n";
        case "mention":
          return `@${person(piece.user_id) ?? "somebody"}`;
        case "page_link":
          return (page(piece.page_id) ?? "Page") || "Untitled";
      }
    })
    .join("");
