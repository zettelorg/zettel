//! What is kept of a deleted workspace for a while.

/// Tables that keep rows of a deleted workspace until those are removed. **Nothing reads one of them for
/// somebody who is no member, and no job does.** Whoever adds a table decides that, and says it here.
pub(super) const UNTIL_REMOVED: [&str; 30] = [
    "ai_connection_workspaces",
    // Numbers of days that are over, which are only read for a member who asks. `Db::clean_up` thins them.
    "ai_usage",
    "ai_workspaces",
    "access_grants",
    "access_lists",
    "audit_log",
    // Only by the id of a file that somebody was let at.
    "blob_chunks",
    "blobs",
    // Only by the statements of `comments/read.rs`, which go by what somebody can read.
    "comment_threads",
    "comments",
    "files",
    "groups",
    // `Db::claim_import` leaves out deleted workspaces.
    "import_items",
    "imports",
    // `Db::claim_preview` and `Db::preview_use` leave them out as well.
    "link_preview_use",
    "link_previews",
    // `Db::clean_log` removes old rows of these, whosever they are.
    "page_doc",
    "page_doc_client",
    "page_doc_damaged",
    "page_doc_unseen",
    "page_doc_update",
    "page_link",
    "page_projection",
    "page_revision",
    "pages",
    "properties",
    "property_options",
    "property_values",
    "spaces",
    "workspace_storage",
];
