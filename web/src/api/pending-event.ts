import type { PageId } from "./pending";

/** What the workspace socket sends. Not generated yet: `pending.ts` says what happens to it. */
export type WorkspaceEvent =
  | { type: "ready" }
  | { type: "resync" }
  | { type: "pages_changed"; page_ids: PageId[] }
  | { type: "pages_removed"; page_ids: PageId[] }
  | { type: "tree_changed" }
  | { type: "access_changed" }
  | { type: "spaces_changed" }
  | { type: "members_changed" }
  | { type: "workspace_changed" }
  | { type: "favorites_changed" };
