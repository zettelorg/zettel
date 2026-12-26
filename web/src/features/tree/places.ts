import { useQuery } from "@tanstack/react-query";

import type { AccessLevel, ParentRef, Space, UserId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";

import type { Tree } from "./model";
import { spacesQuery } from "./queries";
import { useTree } from "./tree";

/** Whether a level lets the reader change a page, or put pages into a space. */
export const canEdit = {
  view: false,
  comment: false,
  edit: true,
  full: true,
} as const satisfies Record<AccessLevel, boolean>;

/** What a page without a title is called wherever it is listed. */
export const UNTITLED = "Untitled";

/** The reader's own private space among `spaces`. */
export function isOwnSpace(space: Space, me: UserId): boolean {
  return space.kind.kind === "private" && space.kind.owner === me;
}

/**
 * The spaces the reader can open, as far as they are known. They are asked for when the socket
 * is ready, next to the tree, and again whenever it says that they changed: this only listens.
 */
export function useSpaces(): readonly Space[] | undefined {
  const { id } = useWorkspace();
  return useQuery({ ...spacesQuery(id), enabled: false }).data;
}

/** A place a page can be put in, by name, as it reads in a sentence. */
export interface Place {
  name: string;
  /** Only the reader can open what is in it: their own private space. */
  onlyMine: boolean;
}

function placeOf(
  parent: ParentRef,
  tree: Tree | null,
  spaces: readonly Space[],
  me: UserId,
): Place {
  if (parent.in === "page") {
    const title = tree?.byId.get(parent.page_id)?.title ?? "";
    return { name: title === "" ? "this page" : `“${title}”`, onlyMine: false };
  }
  const space = spaces.find(({ id }) => id === parent.space_id);
  if (space === undefined) return { name: "this space", onlyMine: false };
  const onlyMine = isOwnSpace(space, me);
  return { name: onlyMine ? "your private space" : space.name, onlyMine };
}

/** Names a space or a page for a sentence about moving something there. */
export function usePlace(parent: ParentRef): Place {
  const state = useTree();
  const spaces = useSpaces() ?? [];
  const me = useMe().user_id;
  return placeOf(parent, state.status === "ready" ? state.tree : null, spaces, me);
}
