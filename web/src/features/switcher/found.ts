import type { Favorite, PageId, PageNode, RecentPage, Space, UserId } from "@/api/types";
import { SHARED_WITH_ME, spaceLabel, UNTITLED, type Tree } from "@/features/tree";
import type { TitleHit } from "@/lib/title-index";

import type { Found, Groups } from "./rows";

/** What the reader can open: the pages, and the spaces they are in. */
export interface Sources {
  tree: Tree;
  spaces: readonly Space[];
  me: UserId;
}

/** How many of the pages opened last are listed before anything is typed. */
export const RECENT_SHOWN = 8;
/** How many favourites are listed below them. Typing finds the others. */
export const FAVOURITES_SHOWN = 20;

/**
 * Where a page is, outermost first: its space, then the pages above it. Only what the reader can
 * open is named. The tree holds nothing else, and a page whose place they may not know is listed
 * under what was shared with them.
 */
export function pathOf({ tree, spaces, me }: Sources, page: PageNode): string[] {
  const above = tree.ancestors(page.id);
  const top = above[0] ?? page;
  const space =
    top.placement.at === "detached" ? undefined : spaces.find(({ id }) => id === top.space_id);
  const place = space === undefined ? SHARED_WITH_ME : spaceLabel(space, me);
  return [place, ...above.map(({ title }) => (title === "" ? UNTITLED : title))];
}

/** A path as one line, cut in the middle when it is long: both ends say more than what is between. */
export function shortPath(path: readonly string[]): string {
  const [first, last] = [path[0], path.at(-1)];
  if (path.length <= 3 || first === undefined || last === undefined) return path.join(" / ");
  return `${first} / … / ${last}`;
}

function found(from: Sources, page: PageNode, more: Partial<Found> = {}): Found {
  return { page, marks: [], path: pathOf(from, page), visited: null, ...more };
}

/**
 * What the list shows before anything is typed: the pages the person opened last, then their
 * favourites. A page they can no longer open is left out, and so is the one on screen.
 */
export function resting(
  from: Sources,
  recent: readonly RecentPage[],
  favourites: readonly Favorite[],
  onScreen: PageId | null = null,
): Pick<Groups, "recent" | "favourites"> {
  const opened: Found[] = [];
  for (const { page_id, visited_at } of recent) {
    // The page on screen is the one opened last, and nobody looks for where they are: the first
    // row is the page before it, so the key and Enter go back and forth between two pages.
    const page = page_id === onScreen ? undefined : from.tree.byId.get(page_id);
    if (page !== undefined) opened.push(found(from, page, { visited: visited_at }));
    if (opened.length === RECENT_SHOWN) break;
  }
  const kept = favourites
    .flatMap(({ page_id }) => from.tree.byId.get(page_id) ?? [])
    .slice(0, FAVOURITES_SHOWN)
    .map((page) => found(from, page));
  return { recent: opened, favourites: kept };
}

/**
 * The pages a text finds, in the order the index gave them: it has weighed the match, how lately
 * and how often the person opened each, and their favourites. Nothing here orders them again.
 */
export function foundByTitle(from: Sources, hits: readonly TitleHit<PageId>[]): Found[] {
  return hits.flatMap(({ id, marks }) => {
    const page = from.tree.byId.get(id);
    return page === undefined ? [] : [found(from, page, { marks })];
  });
}
