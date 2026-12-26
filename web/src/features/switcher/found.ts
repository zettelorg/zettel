import type { Favorite, PageId, PageNode, RecentPage } from "@/api/types";
import { pathOf, type Sources } from "@/features/home";
import type { TitleHit } from "@/lib/title-index";

import type { Found, Groups } from "./rows";

/** How many of the pages opened last are listed before anything is typed. */
export const RECENT_SHOWN = 8;
/** How many favourites are listed below them. Typing finds the others. */
export const FAVOURITES_SHOWN = 20;

function found(from: Sources, page: PageNode, more: Partial<Found> = {}): Found {
  return { page, marks: [], also: null, path: pathOf(from, page), visited: null, ...more };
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
  return hits.flatMap(({ id, name, marks }) => {
    const page = from.tree.byId.get(id);
    if (page === undefined) return [];
    // Found by another of its names: that name is shown next to the title, with the marks in it.
    const other = name === null ? undefined : page.other_names[name];
    return [found(from, page, other === undefined ? { marks } : { also: { name: other, marks } })];
  });
}
