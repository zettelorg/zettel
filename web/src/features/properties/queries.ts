import { queryOptions } from "@tanstack/react-query";

import { parseId } from "@/api/boundary";
import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";

const W = "/api/workspaces/{workspace_id}";

/** The properties of the workspace, which every page can have a value of. */
export const propertiesQuery = (workspace_id: WorkspaceId) =>
  queryOptions({
    queryKey: keys.properties(workspace_id),
    queryFn: ({ signal }) =>
      itemsOf(request(`GET ${W}/properties`, { path: { workspace_id } }, signal)),
    staleTime: 60_000,
  });

/** What these pages are called, of those that the person can open. */
export const pageNamesQuery = (workspace_id: WorkspaceId, all: readonly string[]) => {
  const ids = all.flatMap((id) => parseId("PageId", id) ?? []).slice(0, 100);
  return queryOptions({
    queryKey: [...keys.properties(workspace_id), "named", ids],
    queryFn: ({ signal }) =>
      itemsOf(request(`GET ${W}/pages`, { path: { workspace_id }, query: { ids } }, signal)),
    enabled: ids.length > 0,
    staleTime: 60_000,
  });
};

/** What a page has of its properties, and for a row the columns of its database that it has nothing in. */
export const pagePropertiesQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.pageProperties(workspace_id, page_id),
    queryFn: ({ signal }) =>
      itemsOf(
        request(`GET ${W}/pages/{page_id}/properties`, { path: { workspace_id, page_id } }, signal),
      ),
    staleTime: 5000,
  });
