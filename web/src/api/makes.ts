/**
 * The requests that make something out of what somebody has typed. Each is made once, however often
 * the person sends it without hearing what became of it: see `named-once.ts`. A new one belongs
 * here; `tooling/makes.test.ts` holds the list to the document.
 */
export const MAKES = [
  "POST /api/workspaces",
  "POST /api/workspaces/{workspace_id}/databases",
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/columns",
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/rows",
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/views",
  "POST /api/workspaces/{workspace_id}/groups",
  "POST /api/workspaces/{workspace_id}/invites",
  "POST /api/workspaces/{workspace_id}/pages",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-links",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/threads",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments",
  "POST /api/workspaces/{workspace_id}/properties",
  "POST /api/workspaces/{workspace_id}/properties/{property_id}/options",
  "POST /api/workspaces/{workspace_id}/spaces",
  "POST /api/workspaces/{workspace_id}/tags",
  "POST /api/workspaces/{workspace_id}/tokens",
] as const;
