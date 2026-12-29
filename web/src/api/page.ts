import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { request } from "./request";
import type { PageId, WorkspaceId } from "./types";

/**
 * How long an answer counts as new. Pointing at a button asks ahead, and the screen that opens a
 * moment later must not ask the same again. Every change and every announcement from the
 * workspace marks the answers old at once, whatever their age.
 */
export const ASKED_AHEAD_MS = 5000;

/**
 * A page without its content: its title, where it is, and what the reader may do with it. It is
 * defined here, below the features, because the page, its share dialog and the questions before a
 * change all read it.
 */
export const pageQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.page(workspace_id, page_id),
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/pages/{page_id}",
        { path: { workspace_id, page_id } },
        signal,
      ),
    staleTime: ASKED_AHEAD_MS,
  });

/**
 * The public links of a page, newest first, with the pages above whose links show it as well. Only
 * somebody with full access to the page may ask. No address is in it: the server shows one again
 * to whoever asks for it by itself, and that is kept nowhere here.
 */
export const publicLinksQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.publicLink(workspace_id, page_id),
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/pages/{page_id}/public-links",
        { path: { workspace_id, page_id } },
        signal,
      ),
    staleTime: ASKED_AHEAD_MS,
  });
