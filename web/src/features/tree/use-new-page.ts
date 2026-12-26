import type { Space, UserId } from "@/api/types";
import { useMe } from "@/app/session";

import { canEdit, isOwnSpace, LONGEST_TITLE } from "./names";
import { useSpaces } from "./places";
import { useTreeActions } from "./use-tree-actions";

/** Where a page goes that was asked for without a place: the person's own space, if they have one. */
function homeFor(spaces: readonly Space[], me: UserId): Space | undefined {
  const writable = spaces.filter(({ level }) => canEdit[level]);
  return writable.find((space) => isOwnSpace(space, me)) ?? writable[0];
}

/**
 * Makes a page where the person keeps their own, and opens it: without a title, or called `title`.
 * `null` for a reader who may write nowhere, and until the spaces are known.
 */
export function useNewPage(): ((title?: string) => void) | null {
  const home = homeFor(useSpaces() ?? [], useMe().user_id);
  const { create } = useTreeActions();
  if (home === undefined) return null;
  const parent = { in: "space", space_id: home.id } as const;
  return (title) => {
    create.mutate({ parent, order: { to: "last" }, title: title?.trim().slice(0, LONGEST_TITLE) });
  };
}
