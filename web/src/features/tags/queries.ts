import { queryOptions } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";

const W = "/api/workspaces/{workspace_id}";

/**
 * How long the tags on a page count as new: a field that is focused a moment after the page
 * opened does not ask again. Every change, and every announcement of the workspace, marks them
 * old at once.
 */
const staleTime = 5000;

/**
 * The tags the reader knows, by name. A guest knows those on the pages they can read. This is
 * the one place that asks the server for them: the row of tags on a page, the page of a tag and
 * the filters of a search all read this list, so a change to a tag reaches them together. It is
 * asked for again when a tag changes, or what the reader may open, and otherwise once a minute at
 * most.
 */
export const tagsQuery = (workspace_id: WorkspaceId) =>
  queryOptions({
    queryKey: keys.tags(workspace_id),
    queryFn: ({ signal }) =>
      itemsOf(request(`GET ${W}/tags`, { path: { workspace_id }, query: { name: null } }, signal)),
    staleTime: 60_000,
  });

/** The tags on one page, by name. */
export const pageTagsQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.pageTags(workspace_id, page_id),
    queryFn: ({ signal }) =>
      itemsOf(
        request(`GET ${W}/pages/{page_id}/tags`, { path: { workspace_id, page_id } }, signal),
      ),
    staleTime,
  });
