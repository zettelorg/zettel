import { queryOptions } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";

const DATABASE = "/api/workspaces/{workspace_id}/databases/{page_id}";

/** What a database is made of: its columns with their options, and its views. Its rows are asked for by the `Desk`. */
export const databaseQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.database(workspace_id, page_id),
    queryFn: ({ signal }) =>
      request(`GET ${DATABASE}`, { path: { workspace_id, page_id } }, signal),
    staleTime: 60_000,
  });
