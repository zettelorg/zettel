//! What is kept of a deleted workspace for a while.

/// Tables that keep rows of a deleted workspace until those are removed. **Nothing reads one of them for
/// somebody who is no member, and no job does.** Whoever adds a table decides that, and says it here.
pub(super) const UNTIL_REMOVED: [&str; 39] = [
    "ai_connection_workspaces",
    // Numbers of tokens for each day, today among them. Only the limits of a member who asks read them, and
    // `Db::clean_up` removes old ones.
    "ai_usage",
    "ai_workspaces",
    "access_grants",
    "access_lists",
    "audit_log",
    // Only by the id of a file that somebody was let at.
    "blob_chunks",
    "blobs",
    // A database and what it shows are read with the page that it is, by whoever can open that one.
    "database_columns",
    "database_views",
    "databases",
    // An option that somebody can bring back is read with its property.
    "deleted_option_pages",
    "deleted_options",
    // `Db::marks_left` leaves out deleted workspaces.
    "comment_marks_left",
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
    // `Db::workspaces_done` leaves out deleted workspaces.
    "meaning_done",
    // `Db::pages_without_meaning`, `Db::page_to_read` and `Db::meanings` leave out deleted workspaces.
    "page_meaning",
    "page_projection",
    "page_revision",
    "pages",
    "properties",
    "property_options",
    "property_values",
    // `Db::read_again_step` leaves out deleted workspaces.
    "search_again",
    "spaces",
    "workspace_storage",
];
