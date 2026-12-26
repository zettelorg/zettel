import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { request } from "./request";
import type { WorkspaceId } from "./types";

/**
 * The spaces the reader can open. It is defined here, below the features, because the sidebar,
 * the share dialogs, the trash and the settings all read it, and none of them is above the
 * others. `spaces_changed` on the workspace's connection marks it as out of date.
 */
export const spacesQuery = (workspace: WorkspaceId) =>
  queryOptions({
    queryKey: keys.spaces(workspace),
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/spaces",
        { path: { workspace_id: workspace } },
        signal,
      ),
  });
