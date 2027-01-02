import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { request } from "./request";
import type { MeaningInfo, WorkspaceId } from "./types";

/** A model that is taken out of memory when nobody uses it stays there for longer than this. */
const AWAKE_MS = 3 * 60_000;

/**
 * Where the text of the pages goes for search by meaning. Whoever shows that asks each time, and `workspace_changed` says that
 * it is another place now.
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
    staleTime: 0,
    // Whoever shows it says so themselves, and for the switcher nothing is lost.
    meta: { handles: "all" },
  });

/**
 * For the switcher, which shows nothing of it. Asking has the server load the model again that answers there, so once in some
 * minutes is enough.
 */
export const wakeQuery = (workspace: WorkspaceId) =>
  queryOptions({ ...meaningQuery(workspace), staleTime: AWAKE_MS });

/** Whether the text of the pages leaves this server for search. */
export function goesOut(meaning: MeaningInfo | undefined): boolean {
  switch (meaning?.read_by) {
    case "another_computer":
    case "another_computer_untold":
      return true;
    case "nobody":
    case "this_server":
    case undefined:
      return false;
  }
}
