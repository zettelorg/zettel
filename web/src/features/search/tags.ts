import { queryOptions } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { TagId, WorkspaceId } from "@/api/types";

import type { Named } from "./filters";

/**
 * The tags of a workspace, as far as a search names them: an id and a name each. This is the one
 * module that asks the server for them, so a change to how it answers ends here.
 */
export function tagsQuery(workspace: WorkspaceId) {
  return queryOptions({
    queryKey: [...keys.tags(workspace), "names"] as const,
    queryFn: async ({ signal }): Promise<Named<TagId>[]> => {
      const input = { path: { workspace_id: workspace }, query: { name: null } };
      const tags = await request("GET /api/workspaces/{workspace_id}/tags", input, signal);
      return tags.map(({ id, name }) => ({ id, name }));
    },
    staleTime: 60_000,
  });
}
