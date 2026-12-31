import { canEdit, isOwnSpace } from "@/api/spaces";
import type { PageNode, Space, UserId } from "@/api/types";

export { canEdit, isOwnSpace };

/** What a page without a title is called wherever it is listed. */
export const UNTITLED = "Untitled";

/** The one word for a page that a public link shows, wherever such a page is marked. */
export const PUBLIC = "Public";
/** The same for whoever points at the mark. */
export const PUBLIC_MEANS = "Anybody with the link can read this page, without an account";

/** How a page is called in a sentence. */
export function called({ title }: Pick<PageNode, "title">): string {
  return title === "" ? "this untitled page" : `“${title}”`;
}

/** What a move changes besides the place, said before anybody chooses one. */
export const PLACE_DECIDES = "The place decides who can open a page, unless it is restricted.";

/** Several pages in a sentence, where naming each would be too much. */
export const countedPages = (count: number): string =>
  count === 1 ? "1 page" : `${count.toLocaleString()} pages`;

/** A sentence starts with a capital letter, also when it starts with how a page is called. */
export function sentenceStart(text: string): string {
  return text.charAt(0).toLocaleUpperCase() + text.slice(1);
}

/** What the section of pages is called whose place the reader may not know. */
export const SHARED_WITH_ME = "Shared with me";

/** What a space is called wherever it is named: the reader's own private one is "Private". */
export function spaceLabel(space: Space, me: UserId): string {
  return isOwnSpace(space, me) ? "Private" : space.name;
}

/**
 * What a copy of a page left out, in words, or `null` when it left out nothing: the pages inside
 * it that have an access list of their own are not copied.
 */
export function leftOutOfCopy(skipped: number): string | null {
  if (skipped === 0) return null;
  const pages =
    skipped === 1
      ? "1 restricted page inside it was"
      : `${skipped} restricted pages inside it were`;
  return `${pages} left out of the copy.`;
}
