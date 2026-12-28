import type { ParentRef, Space, UserId } from "@/api/types";
import { useMe } from "@/app/session";

import type { Tree } from "./model";
import { isOwnSpace } from "./names";
import { useTree, useTreeView } from "./tree";

/**
 * The spaces the reader can open, or `undefined` until they are known. They come with the tree,
 * and change on screen in the same step as the tree does.
 */
export function useSpaces(): readonly Space[] | undefined {
  const view = useTreeView();
  return view.loaded ? view.spaces : undefined;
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

/** Whether a place is there for the reader, as far as the tree knows. */
export type PlaceState = "there" | "gone" | "unknown";

/**
 * Whether a place that was chosen earlier is still one. `unknown` until the tree is read: then
 * every page and space that the reader can open is in it, and one that is not has gone, to the
 * trash or for good, or is no longer theirs to open. No place at all is `there`.
 */
export function usePlaceState(parent: ParentRef | null): PlaceState {
  const state = useTree();
  const spaces = useSpaces();
  if (parent === null) return "there";
  if (state.status !== "ready" || spaces === undefined) return "unknown";
  const has =
    parent.in === "page"
      ? state.tree.byId.has(parent.page_id)
      : spaces.some(({ id }) => id === parent.space_id);
  return has ? "there" : "gone";
}

/** Names a space or a page for a sentence about moving something there. */
export function usePlace(parent: ParentRef): Place {
  const state = useTree();
  const spaces = useSpaces() ?? [];
  const me = useMe().user_id;
  return placeOf(parent, state.status === "ready" ? state.tree : null, spaces, me);
}
