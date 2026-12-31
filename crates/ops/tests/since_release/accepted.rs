//! What works no more as it did in the last release, and why. Each is a line that the test prints, or its beginning: the
//! name of a type stands for all that is in it. Once a release is out, nothing is left here.

pub(crate) const ACCEPTED: &[(&[&str], &str)] = &[
    (
        &["MovePage", "NewPage", "RestorePage"],
        "The place of a page is said in plain fields, such as `parent_page_id`, which a model and a person get right at once.",
    ),
    (
        &["PageEdit"],
        "Several changes of a page go in one request, in plain fields. The old body for a title is still taken.",
    ),
    (
        &["WriteBody", "WriteMarkdown"],
        "What to do with a text is said in plain fields, and `expected` can be left out.",
    ),
    (
        &["SetGrant"],
        "Who is meant is said in plain fields, also by name or by email address, and `level: none` takes access away.",
    ),
    (
        &["SpaceEdit", "TagEdit"],
        "Several changes go in one request, in plain fields.",
    ),
    (
        &["SearchRequest.filters"],
        "What a search is limited to is in plain fields beside its words.",
    ),
    (
        &["NewThread.target"],
        "The words that a thread is about are said with `start` and `end`.",
    ),
    (
        &["RenameVersion.name"],
        "`\"\"` takes the name of a version away, and no longer `null`, which says the same as nothing everywhere.",
    ),
    (
        &["CreatedPage.node", "DuplicatedPage.page", "Page.node"],
        "What a page is stands at the top of the answer, `id` first, and no longer in a thing inside it.",
    ),
    (
        &["Space.position"],
        "Where a space stands among the others is `sort_key`, as for a page: `position` is what a request says about a place.",
    ),
    (
        &[
            "AiConversationTurns.earlier",
            "AiConversationTurns.turns",
            "AuditPage.entries",
            "FileList.files",
            "LinkPreviewList.previews",
            "NotificationList.notifications",
            "PageList.pages",
            "PagePublicLinks.links",
            "PublicPageList.pages",
            "SearchResponse.hits",
            "ThreadList.threads",
            "ThreadWithComments.comments",
            "TokenActivityPage.entries",
            "TrashPart.pages",
            "TreePage.pages",
            "VersionList.versions",
            "WorkspacePublicLinks.links",
            "copy_files answer",
            "list_accounts answer",
            "list_all_workspaces answer",
            "list_assistant_conversations answer",
            "list_favorites answer",
            "list_groups answer",
            "list_guest_invites answer",
            "list_imports answer",
            "list_invites answer",
            "list_members answer",
            "list_orphans answer",
            "list_pages answer",
            "list_recent_pages answer",
            "list_sessions answer",
            "list_spaces answer",
            "list_sso_rules answer",
            "list_tags answer",
            "list_tags_on_page answer",
            "list_token_reads answer",
            "list_tokens answer",
            "list_unread_workspaces answer",
        ],
        "Every list is `{ items, next }`, so whoever can read one can read all of them, and sees whether there is more.",
    ),
    (
        &[
            "get_assistant_conversation?before",
            "list_audit?before",
            "list_instance_audit?before",
            "list_notifications?before",
            "list_public_links?before",
            "list_token_activity?before",
            "list_versions?before",
        ],
        "The next part of every list is asked for in one way: with its `next` as `after`.",
    ),
    (
        &["Comment"],
        "Whoever changes a comment gets it in `comment`, beside what it said before.",
    ),
    (
        &["TokenReach(kind=workspace).mcp"],
        "What a new token may do over MCP is its scope alone, so there is nothing to say about it any more.",
    ),
];
