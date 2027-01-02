import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { request } from "./request";
import type { WorkspaceId } from "./types";

/** A model that is taken out of memory when nobody uses it stays there for longer than this. */
const AWAKE_MS = 3 * 60_000;

/**
 * Where the text of the pages goes for search by meaning. Asking has the server load the model again that
 * answers there, so the switcher asks when it opens, and not again for some minutes.
 */
export const meaningQuery = (workspace: WorkspaceId) =>
  queryOptions({
    queryKey: keys.meaning(workspace),
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/search/meaning",
        { path: { workspace_id: workspace } },
        signal,
      ),
    staleTime: AWAKE_MS,
    // Whoever shows it says so themselves, and for the switcher nothing is lost.
    meta: { handles: "all" },
  });
