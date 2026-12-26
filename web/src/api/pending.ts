import type { SessionState, WorkspaceId, WorkspaceSummary } from "./types";

/** The routes the UI needs, spelled as `mise run gen` will write them. */
export interface ApiRoutes {
  "GET /api/session": { path: null; query: null; body: null; response: SessionState };
  "POST /api/auth/logout": { path: null; query: null; body: null; response: null };
  "GET /api/workspaces/{workspace_id}": {
    path: { workspace_id: WorkspaceId };
    query: null;
    body: null;
    response: WorkspaceSummary;
  };
}
