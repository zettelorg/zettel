import type { PageNode, Space, UserId } from "@/api/types";
import { SHARED_WITH_ME, spaceLabel, UNTITLED, type Tree } from "@/features/tree";

/** What the reader can open: the pages, and the spaces they are in. */
export interface Sources {
  tree: Tree;
  spaces: readonly Space[];
  me: UserId;
}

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
