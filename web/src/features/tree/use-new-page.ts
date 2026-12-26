import { fitted, onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";
import type { PageId, ParentRef, Space, UserId } from "@/api/types";
import { useMe } from "@/app/session";

import { called, canEdit, isOwnSpace, spaceLabel } from "./names";
import { useSpaces } from "./places";
import { useTree } from "./tree";
import { useTreeActions } from "./use-tree-actions";

/** Where a page goes that was asked for without a place: the person's own space, if they have one. */
function homeFor(spaces: readonly Space[], me: UserId): Space | undefined {
  const writable = spaces.filter(({ level }) => canEdit[level]);
  return writable.find((space) => isOwnSpace(space, me)) ?? writable[0];
}

/** A place a new page can be made in. */
export interface NewPagePlace {
  /** As it reads after "New page in": "Private", the name of a space, or how a page is called. */
  name: string;
  /** Makes the page there, and opens it: without a title, or called `title`. */
  make: (title?: string) => void;
}

/** Where a new page can go for somebody who looks at a page: inside it, and where they keep their own. */
export interface NewPagePlaces {
  /** Inside the page that is open, for a reader who may edit it. */
  here: NewPagePlace | null;
  /** The person's own space, or the first one they may write in. */
  home: NewPagePlace | null;
}

/**
 * The places a new page can be made in while `open` is on screen. Both are `null` for a reader
 * who may write nowhere, and until the spaces are known.
 */
export function useNewPagePlaces(open: PageId | null): NewPagePlaces {
  const me = useMe().user_id;
  const home = homeFor(useSpaces() ?? [], me);
  const state = useTree();
  const { create } = useTreeActions();
  const page = open === null || state.status !== "ready" ? undefined : state.tree.byId.get(open);
  const makeIn = (parent: ParentRef) => (title?: string) => {
    // As the server takes a title: on one line, and no longer than it allows.
    const named = title === undefined ? undefined : fitted(onOneLine(title).trim(), PAGE_TITLE_MAX);
    create.mutate({ parent, order: { to: "last" }, title: named?.text });
  };
  return {
    here:
      page === undefined || !canEdit[page.level]
        ? null
        : { name: called(page), make: makeIn({ in: "page", page_id: page.id }) },
    home:
      home === undefined
        ? null
        : { name: spaceLabel(home, me), make: makeIn({ in: "space", space_id: home.id }) },
  };
}

/**
 * Makes a page where the person keeps their own, and opens it: without a title, or called `title`.
 * `null` for a reader who may write nowhere, and until the spaces are known.
 */
export function useNewPage(): ((title?: string) => void) | null {
  return useNewPagePlaces(null).home?.make ?? null;
}
