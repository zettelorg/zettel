import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { itemsOf } from "./list";
import { request } from "./request";
import type { AccessLevel, Space, UserId, WorkspaceId } from "./types";

/**
 * The spaces the reader can open. It is defined here, below the features, because the sidebar,
 * the share dialogs, the trash and the settings all read it, and none of them is above the
 * others. `spaces_changed` on the workspace's connection marks it as out of date.
 */
export const spacesQuery = (workspace: WorkspaceId) =>
  queryOptions({
    queryKey: keys.spaces(workspace),
    queryFn: ({ signal }) =>
      itemsOf(
        request(
          "GET /api/workspaces/{workspace_id}/spaces",
          { path: { workspace_id: workspace } },
          signal,
        ),
      ),
  });

/** Whether a level lets the reader change a page, or put pages into a space. */
export const canEdit = {
  view: false,
  comment: false,
  edit: true,
  full: true,
} as const satisfies Record<AccessLevel, boolean>;

/** Whether `space` is the reader's own private one. */
export function isOwnSpace(space: Space, me: UserId): boolean {
  return space.kind.kind === "private" && space.kind.owner === me;
}

/**
 * The reader's own private space, if they have one that they may put pages into. A guest has
 * none, and neither has somebody whose space an admin took over while they were one.
 */
export function ownSpace(spaces: readonly Space[], me: UserId): Space | undefined {
  return spaces.find((space) => isOwnSpace(space, me) && canEdit[space.level]);
}
