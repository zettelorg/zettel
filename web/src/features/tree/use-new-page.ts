import { fitted, onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";
import type { Space, UserId } from "@/api/types";
import { useMe } from "@/app/session";

import { canEdit, isOwnSpace } from "./names";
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
    // As the server takes a title: on one line, and no longer than it allows.
    const named = title === undefined ? undefined : fitted(onOneLine(title).trim(), PAGE_TITLE_MAX);
    create.mutate({ parent, order: { to: "last" }, title: named?.text });
  };
}
