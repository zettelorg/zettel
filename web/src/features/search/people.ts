import { queryOptions } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { UserId, WorkspaceId } from "@/api/types";

import type { Named } from "./filters";

/**
 * The people of a workspace, as far as a search names them. A guest may not ask who they are, and
 * gets nobody: "me" is always there without asking.
 */
export function peopleQuery(workspace: WorkspaceId) {
  return queryOptions({
    queryKey: [...keys.members(workspace), "names"] as const,
    queryFn: async ({ signal }): Promise<Named<UserId>[]> => {
      const path = { workspace_id: workspace };
      const members = await itemsOf(
        request("GET /api/workspaces/{workspace_id}/members", { path }, signal),
      );
      return members.map(({ user_id, display_name }) => ({ id: user_id, name: display_name }));
    },
    staleTime: 60_000,
    retry: false,
    // Whoever may not ask is not told so in a toast: the list is short, and that is all.
    meta: { handles: "all" },
  });
}
