import { routeUrl } from "./route";
import type { ApiRoutes, ExportFormat, PageId, SpaceId, WorkspaceId } from "./types";

/** The routes that answer with an export: a ZIP that the server writes while the browser saves it. */
type ExportRoutes = {
  [
    Route in keyof ApiRoutes as Route extends `GET ${string}/export` ? Route : never
  ]: ApiRoutes[Route];
};

/** What an export is of: all of a workspace, one space, or a page with what is below it. */
export type Exported =
  | { what: "workspace" }
  | { what: "space"; space: SpaceId }
  | { what: "page"; page: PageId };

function address<Route extends keyof ExportRoutes>(
  route: Route,
  input: Pick<ExportRoutes[Route], "path" | "query">,
): string {
  return routeUrl(route, input).url;
}

/**
 * Where the browser gets an export from. It is a link and no request of ours: an export can be
 * larger than memory, and the browser writes it to the disk as it comes. The server names the file.
 */
export function exportUrl(
  workspace: WorkspaceId,
  exported: Exported,
  format: ExportFormat,
): string {
  const query = { format };
  switch (exported.what) {
    case "workspace":
      return address("GET /api/workspaces/{workspace_id}/export", {
        path: { workspace_id: workspace },
        query,
      });
    case "space":
      return address("GET /api/workspaces/{workspace_id}/spaces/{space_id}/export", {
        path: { workspace_id: workspace, space_id: exported.space },
        query,
      });
    case "page":
      return address("GET /api/workspaces/{workspace_id}/pages/{page_id}/export", {
        path: { workspace_id: workspace, page_id: exported.page },
        query,
      });
  }
}
