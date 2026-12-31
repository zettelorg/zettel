import { today } from "./days";
import { routeUrl } from "./route";
import type { ApiRoutes, PageId, ViewId, WorkspaceId } from "./types";

const CSV = "GET /api/workspaces/{workspace_id}/databases/{page_id}/csv";

/** Where the browser gets the rows of a view as a file for a spreadsheet. The server names the file. */
export function csvUrl(workspace_id: WorkspaceId, page_id: PageId, view_id: ViewId): string {
  const input: Pick<ApiRoutes[typeof CSV], "path" | "query"> = {
    path: { workspace_id, page_id },
    query: { view_id, today: today() },
  };
  return routeUrl(CSV, input).url;
}
