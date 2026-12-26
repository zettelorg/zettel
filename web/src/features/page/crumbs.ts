import type { PageNode, Space, UserId } from "@/api/types";

import { shownName } from "./names";

/** One step of the way to a page: a space, which has no screen of its own, or a page above it. */
export interface Crumb {
  key: string;
  name: string;
  /** The page to go to, or `null` for a space. */
  page: PageNode | null;
}

/** The space a page is in, as a crumb, if the reader can open it. */
function spaceCrumb(top: PageNode, spaces: readonly Space[], me: UserId): Crumb | null {
  // A detached page has a parent the reader may not see. Nothing says where it really is.
  if (top.placement.at !== "root") return null;
  const space = spaces.find(({ id }) => id === top.space_id);
  if (space === undefined) return null;
  const own = space.kind.kind === "private" && space.kind.owner === me;
  return { key: space.id, name: own ? "Private" : space.name, page: null };
}

/**
 * What stands above a page: its space, then `ancestors`, outermost first. `top` is the outermost
 * page the reader can open: the first ancestor, or the page itself. A page whose place the reader
 * may not know starts at itself.
 */
export function crumbsAbove(
  ancestors: readonly PageNode[],
  top: PageNode,
  spaces: readonly Space[],
  me: UserId,
): Crumb[] {
  const space = spaceCrumb(top, spaces, me);
  const pages = ancestors.map((page) => ({ key: page.id, name: shownName(page.title), page }));
  return space === null ? pages : [space, ...pages];
}

export interface Trail {
  /** Drawn before the fold. */
  first: readonly Crumb[];
  /** Folded away, behind a button that lists them. */
  hidden: readonly Crumb[];
  /** Drawn after the fold, next to the page itself. */
  last: readonly Crumb[];
}

/**
 * Which of the crumbs above a page are drawn when there is room for `room` of them. The middle is
 * folded away first: the outermost says which part of the workspace this is, and the nearest
 * where a step up leads.
 */
export function trail(above: readonly Crumb[], room: number): Trail {
  if (above.length <= room) return { first: above, hidden: [], last: [] };
  const first = room >= 2 ? above.slice(0, 1) : [];
  const last = room === 0 ? [] : above.slice(above.length - Math.max(room - 1, 1));
  return { first, hidden: above.slice(first.length, above.length - last.length), last };
}
