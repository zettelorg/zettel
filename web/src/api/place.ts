import type { AccessChangeConsent, MovePage, PageNode, PageOrder, ParentRef } from "./types";

/**
 * A place for a page, as the app thinks of it: what the page is in, and where among the pages there. The tree
 * needs both to show a move before the server has answered.
 */
export interface PagePlace {
  parent: ParentRef;
  order: PageOrder;
}

/** What a request says about a place: what the page goes into, and beside which page or at which end of it. */
type SaidPlace = Pick<
  MovePage,
  "parent_page_id" | "space_id" | "before_page_id" | "after_page_id" | "position"
>;

/**
 * A place in the words of a request: the one way from the app's own idea of it to a body. Beside another
 * page it still says what that one is in. If it is somewhere else by the time that the request arrives, the
 * server refuses: whoever has seen a place, and perhaps agreed to its readers, meant no other.
 */
export function sayPlace({ parent, order }: PagePlace): SaidPlace {
  const within =
    parent.in === "page" ? { parent_page_id: parent.page_id } : { space_id: parent.space_id };
  switch (order.to) {
    case "before":
      return { ...within, before_page_id: order.page_id };
    case "after":
      return { ...within, after_page_id: order.page_id };
    case "first":
    case "last":
      return { ...within, position: order.to };
  }
}

/** What an answer says of where a page is: the same words as a request, and the space that it is in, however deep. */
export type PlaceNow = Pick<PageNode, "parent_page_id" | "space_id" | "in_space_id" | "detached">;

/** What a page is in. `null` if its reader cannot open that, and so nothing says what it is. */
export function parentRefOf({ parent_page_id, space_id }: PlaceNow): ParentRef | null {
  if (parent_page_id !== null) return { in: "page", page_id: parent_page_id };
  return space_id === null ? null : { in: "space", space_id };
}

/**
 * Where a page is that stands in `parent`, as the server will say it. `above` is that parent, if it is a page: what is in
 * it is in the same space. This and `parentRefOf` are the one way between the app's own idea of a place and an answer.
 */
export const placeIn = (
  parent: ParentRef,
  above: Pick<PlaceNow, "in_space_id"> | undefined,
): PlaceNow =>
  parent.in === "space"
    ? {
        parent_page_id: null,
        space_id: parent.space_id,
        in_space_id: parent.space_id,
        detached: false,
      }
    : {
        parent_page_id: parent.page_id,
        space_id: null,
        in_space_id: above?.in_space_id ?? null,
        detached: false,
      };

/** Where a page goes when it leaves the trash: back to where it was, or to the end of another place. */
export type RestoreTo =
  | { to: "original" }
  | { to: "into"; parent: ParentRef; access_change: AccessChangeConsent };

/** The same in the words of a request. Where it was, nobody's access changes, so there is nothing to agree to. */
export function sayRestore(to: RestoreTo): MovePage {
  switch (to.to) {
    case "original":
      return { access_change: "ask" };
    case "into":
      return {
        ...sayPlace({ parent: to.parent, order: { to: "last" } }),
        access_change: to.access_change,
      };
  }
}
