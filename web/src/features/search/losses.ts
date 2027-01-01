import type { PageId, WorkspaceEvent } from "@/api/types";

/**
 * After which events somebody may be able to open less than before, whatever page it is. The access of
 * any can be another one, and after a gap in the connection nobody knows what was missed.
 */
const mayTakeAway = {
  access_changed: true,
  tree_changed: true,
  spaces_changed: true,
  ready: true,
  resync: true,
  pages_changed: false,
  members_changed: false,
  workspace_changed: false,
  favorites_changed: false,
  inbox_changed: false,
  tags_changed: false,
  values_changed: false,
  properties_changed: false,
} as const satisfies Record<Exclude<WorkspaceEvent["type"], "pages_removed">, boolean>;

/**
 * The pages that nobody may be shown any more after `event`, as far as this browser is told: these,
 * or `"any"` of them, or `null` for none. A page need not be in the tree for that: a row of a database
 * is in none.
 */
export function lostWith(event: WorkspaceEvent): ReadonlySet<PageId> | "any" | null {
  if (event.type === "pages_removed") return new Set(event.page_ids);
  return mayTakeAway[event.type] ? "any" : null;
}
