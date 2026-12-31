import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

const openapi: unknown = JSON.parse(
  readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8"),
);

/** The operations of the document that name the least scope a token needs for them. */
function byScope(): Map<string, string[]> {
  const found = new Map<string, string[]>();
  JSON.stringify(openapi, (_key, value: unknown) => {
    if (typeof value !== "object" || value === null) return value;
    if (!("x-token" in value && "operationId" in value)) return value;
    const { "x-token": scope, operationId } = value;
    if (typeof scope === "string" && typeof operationId === "string") {
      found.set(scope, [...(found.get(scope) ?? []), operationId].sort());
    }
    return value;
  });
  return found;
}

/**
 * The routes that the words of the token form were written from, by the least scope a token
 * needs for each. The form says what a scope lets a token do: `means` in
 * src/features/settings/tokens/scopes.ts.
 */
const writtenFrom = {
  write: [
    "add_column",
    "add_comment",
    "answer_thread",
    "change_comment",
    "change_option",
    "change_page",
    "change_page_properties",
    "change_property",
    "change_rows",
    "change_tag",
    "change_view",
    "copy_files",
    "create_database",
    "create_option",
    "create_page",
    "create_property",
    "create_row",
    "create_tag",
    "create_thread",
    "create_view",
    "duplicate_page",
    "fetch_file",
    "get_version",
    "get_version_changes",
    "list_versions",
    "move_column",
    "move_page",
    "move_pages",
    "move_row",
    "read_version",
    "remove_column",
    "rename_version",
    "restore_page",
    "restore_pages",
    "restore_version",
    "set_notification_state",
    "set_notifications_read",
    "set_thread_state",
    "tag_page",
    "tag_pages",
    "trash_page",
    "trash_pages",
    "untag_page",
    "upload_file",
    "write_page",
    "write_page_blocks",
  ],
  full: [
    "change_page_to_database",
    "change_space",
    "delete_comment",
    "delete_option",
    "delete_page",
    "delete_property",
    "delete_space",
    "delete_thread",
    "delete_view",
    "inherit_page_access",
    "restore_option",
    "restore_property",
    "restrict_page",
    "set_page_access",
    "set_space_access",
  ],
  // No route here adds or removes a member, or makes an invite: a token can do neither.
  admin: [
    "add_group_member",
    "change_member_role",
    "create_group",
    "create_space",
    "delete_group",
    "delete_tag",
    "get_search_state",
    "list_audit",
    "list_invites",
    "rebuild_search",
    "remove_group_member",
    "rename_group",
    "rename_workspace",
  ],
} as const;

it.each(["write", "full", "admin"] as const)(
  "still describes the scope %s from the routes that need it",
  (scope) => {
    const hint = "read the texts in tokens/scopes.ts again, then bring this list up to date";
    expect(byScope().get(scope), hint).toEqual(writtenFrom[scope]);
  },
);
