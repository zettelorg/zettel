import { queryOptions, skipToken } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { beginningOf, itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { WorkspaceId } from "@/api/types";

import type { TreeSnapshot } from "./store";

export { spacesQuery } from "@/api/spaces";

/** The reader's favourites, in their order. */
export const favoritesQuery = (workspace: WorkspaceId) =>
  queryOptions({
    queryKey: keys.favorites(workspace),
    queryFn: ({ signal }) =>
      itemsOf(
        request(
          "GET /api/workspaces/{workspace_id}/favorites",
          { path: { workspace_id: workspace } },
          signal,
        ),
      ),
  });

/** The pages the reader opened last, newest first: as many as the server gives at once. */
export const recentQuery = (workspace: WorkspaceId) =>
  queryOptions({
    queryKey: keys.recent(workspace),
    queryFn: ({ signal }) =>
      beginningOf(
        request(
          "GET /api/workspaces/{workspace_id}/recent",
          { path: { workspace_id: workspace }, query: { after: null } },
          signal,
        ),
      ),
  });

/**
 * Where the tree is kept as the server last said it, so that it can be saved with the rest of the
 * cache and shown before the first answer. Nothing asks the server through this: the tree is read
 * part by part after `ready`, and kept current by events.
 */
export const savedTree = (workspace: WorkspaceId) =>
  queryOptions<TreeSnapshot>({
    queryKey: keys.tree(workspace),
    queryFn: skipToken,
    staleTime: Infinity,
    gcTime: Infinity,
  });
