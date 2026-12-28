//! Reads the schema back from Postgres and holds every table to the rules that keep workspaces
//! apart. A migration that breaks one fails here, not in a review.

use std::collections::BTreeSet;

use anyhow::Result;
use sqlx::PgPool;
use zettel_db::Constraint;
use zettel_test_support::TestDb;

/// Tables whose rows belong to the server or to a person, not to a workspace.
const GLOBAL: [&str; 18] = [
    "_sqlx_migrations",
    "ai_connections",
    "ai_models",
    "blob_stores",
    "done_changes",
    // Of workspaces that may be gone.
    "dropped_blobs",
    "identities",
    "instance_audit_log",
    "instance_settings",
    "password_resets",
    "server_writer",
    "sessions",
    "sso_attempts",
    // As they are in the settings, also for workspaces that there are not.
    "sso_group_rules",
    "sso_pending_links",
    "sso_sessions",
    "users",
    "workspaces",
];

/// Tables whose rows belong to one workspace.
const TENANT: [&str; 42] = [
    "access_grants",
    "access_lists",
    "ai_agreements",
    "ai_connection_workspaces",
    "ai_workspaces",
    "api_tokens",
    "audit_log",
    "blob_chunks",
    "blobs",
    "comment_threads",
    "comments",
    "files",
    "group_members",
    "groups",
    "import_items",
    "imports",
    "invites",
    "link_preview_use",
    "link_previews",
    "membership_rules",
    "memberships",
    "notifications",
    "page_doc",
    "page_doc_client",
    "page_doc_damaged",
    "page_doc_unseen",
    "page_doc_update",
    "page_favorites",
    "page_link",
    "page_mentions",
    "page_projection",
    "page_revision",
    "page_visits",
    "pages",
    "properties",
    "property_options",
    "property_values",
    "public_links",
    "spaces",
    "token_activity",
    "token_reads",
    "workspace_storage",
];

/// Tables without a primary key. They need a unique key that contains `workspace_id` instead.
const WITHOUT_PRIMARY_KEY: [&str; 1] = ["access_grants"];

/// Every way the schema breaks the rules.
async fn problems(pool: &PgPool) -> Result<Vec<String>> {
    let mut problems = unlisted(pool).await?;
    problems.extend(no_workspace_column(pool).await?);
    problems.extend(primary_key_without_workspace(pool).await?);
    problems.extend(reference_without_workspace(pool).await?);
    problems.extend(index_starting_with_workspace(pool).await?);
    Ok(problems)
}

async fn unlisted(pool: &PgPool) -> Result<Vec<String>> {
    let mut found: Vec<String> = sqlx::query_scalar(
        "SELECT relname::text FROM pg_class
          WHERE relnamespace = 'public'::regnamespace AND relkind IN ('r', 'p')",
    )
    .fetch_all(pool)
    .await?;
    found.sort();
    let known = |table: &str| GLOBAL.contains(&table) || TENANT.contains(&table);
    let new = found
        .iter()
        .filter(|table| !known(table))
        .map(|table| format!("{table}: in neither list"));
    let gone = GLOBAL
        .iter()
        .chain(&TENANT)
        .filter(|table| !found.iter().any(|name| name == *table))
        .map(|table| format!("{table}: listed, but does not exist"));
    Ok(new.chain(gone).collect())
}

/// Takes every table that is not known to be global, so that a table in neither list is checked too.
async fn no_workspace_column(pool: &PgPool) -> Result<Vec<String>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c
          WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p')
            AND c.relname <> ALL($1) AND NOT EXISTS (
              SELECT 1 FROM pg_attribute a
               WHERE a.attrelid = c.oid AND a.attname = 'workspace_id' AND a.attnotnull)",
    )
    .bind(GLOBAL.as_slice())
    .fetch_all(pool)
    .await?;
    Ok(tables
        .into_iter()
        .map(|table| format!("{table}: no `workspace_id NOT NULL`"))
        .collect())
}

async fn primary_key_without_workspace(pool: &PgPool) -> Result<Vec<String>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT t.name FROM unnest($1::text[]) AS t(name)
          WHERE t.name <> ALL($2) AND NOT EXISTS (
            SELECT 1 FROM pg_constraint k JOIN pg_attribute a
                ON a.attrelid = k.conrelid AND a.attnum = k.conkey[1]
             WHERE k.conrelid = to_regclass(t.name) AND k.contype = 'p' AND a.attname = 'workspace_id')",
    )
    .bind(TENANT.as_slice())
    .bind(WITHOUT_PRIMARY_KEY.as_slice())
    .fetch_all(pool)
    .await?;
    Ok(tables
        .into_iter()
        .map(|table| format!("{table}: its primary key does not start with workspace_id"))
        .collect())
}

/// Foreign keys between tables of workspaces that would let a row point into another workspace.
async fn reference_without_workspace(pool: &PgPool) -> Result<Vec<String>> {
    let keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT k.conrelid::regclass::text, k.conname::text
           FROM pg_constraint k
          WHERE k.contype = 'f' AND k.connamespace = 'public'::regnamespace
            AND k.conrelid::regclass::text <> ALL($1) AND k.confrelid::regclass::text <> ALL($1)
            AND NOT EXISTS (
              SELECT 1 FROM unnest(k.conkey, k.confkey) AS pair(own, target)
                JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = pair.own
                JOIN pg_attribute b ON b.attrelid = k.confrelid AND b.attnum = pair.target
               WHERE a.attname = 'workspace_id' AND b.attname = 'workspace_id')",
    )
    .bind(GLOBAL.as_slice())
    .fetch_all(pool)
    .await?;
    Ok(keys
        .into_iter()
        .map(|(table, key)| format!("{table}: {key} does not pair workspace_id with workspace_id"))
        .collect())
}

/// Before the first `ANALYZE` the planner cannot tell indexes apart, and would check foreign keys on
/// these two tables by reading a whole workspace.
async fn index_starting_with_workspace(pool: &PgPool) -> Result<Vec<String>> {
    let indexes: Vec<String> = sqlx::query_scalar(
        "SELECT i.indexrelid::regclass::text
           FROM pg_index i JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
           JOIN pg_class t ON t.oid = i.indrelid
          WHERE t.relname IN ('pages', 'access_lists') AND a.attname = 'workspace_id'
            AND NOT i.indisprimary AND i.indexrelid::regclass::text NOT LIKE '%\\_space\\_id\\_key'",
    )
    .fetch_all(pool)
    .await?;
    Ok(indexes
        .into_iter()
        .map(|index| format!("{index}: starts with workspace_id, see the pages migration"))
        .collect())
}

#[tokio::test]
async fn every_table_keeps_workspaces_apart() -> Result<()> {
    let db = TestDb::new().await?;
    assert_eq!(problems(db.pool()).await?, [""; 0]);
    db.close().await
}

/// Each statement breaks one rule. The table it makes is in neither list as well.
#[tokio::test]
async fn a_table_that_breaks_a_rule_is_found() -> Result<()> {
    for (sql, want) in [
        (
            "CREATE TABLE notes (id UUID PRIMARY KEY)",
            "notes: no `workspace_id NOT NULL`",
        ),
        (
            "CREATE TABLE notes (workspace_id UUID, id UUID PRIMARY KEY)",
            "notes: no `workspace_id NOT NULL`",
        ),
        (
            "CREATE TABLE notes (workspace_id UUID NOT NULL REFERENCES workspaces, group_id UUID)",
            "notes: in neither list",
        ),
        (
            "CREATE TABLE notes (workspace_id UUID NOT NULL, group_id UUID,
               CONSTRAINT notes_group FOREIGN KEY (group_id, workspace_id)
               REFERENCES groups (workspace_id, id))",
            "notes: notes_group does not pair workspace_id with workspace_id",
        ),
        (
            "ALTER TABLE groups DROP CONSTRAINT groups_pkey CASCADE, ADD PRIMARY KEY (id)",
            "groups: its primary key does not start with workspace_id",
        ),
        (
            "DROP TABLE audit_log",
            "audit_log: listed, but does not exist",
        ),
        (
            "CREATE INDEX pages_by_title ON pages (workspace_id, title)",
            "pages_by_title: starts with workspace_id, see the pages migration",
        ),
    ] {
        let db = TestDb::new().await?;
        sqlx::raw_sql(sql).execute(db.pool()).await?;
        let found = problems(db.pool()).await?;
        assert!(
            found.iter().any(|problem| problem == want),
            "{sql}: {found:?}"
        );
        db.close().await?;
    }
    Ok(())
}

/// Unique and foreign keys that only a bug can violate, so breaking one is a 500 and belongs in the
/// log: the hash of a random secret, an account or workspace that was looked up in the same
/// transaction, a row that is replaced on purpose (`password_resets_user_key`) or added to when it is
/// there (`token_activity_refused`), the tree of pages and their access lists and files, which only change
/// under the workspace's lock, or what is on a page, which is stored by statements that find the page first.
const ONLY_A_BUG: [&str; 111] = [
    "access_grants.access_grants_granted_by_fkey",
    "access_grants.access_grants_grantee_key",
    "access_grants.access_grants_list_fkey",
    "access_lists.access_lists_inherits_fkey",
    "access_lists.access_lists_last_owner_id_fkey",
    "access_lists.access_lists_page_fkey",
    "access_lists.access_lists_page_key",
    "access_lists.access_lists_space_default",
    "access_lists.access_lists_space_fkey",
    "access_lists.access_lists_space_id_key",
    "access_lists.access_lists_workspace_id_fkey",
    "ai_agreements.ai_agreements_member_fkey",
    "ai_connection_workspaces.ai_connection_workspaces_connection_id_fkey",
    "ai_connection_workspaces.ai_connection_workspaces_workspace_id_fkey",
    "ai_models.ai_models_connection_id_fkey",
    "ai_workspaces.ai_workspaces_model_fkey",
    "ai_workspaces.ai_workspaces_workspace_id_fkey",
    "api_tokens.api_tokens_member_fkey",
    "api_tokens.api_tokens_space_fkey",
    "api_tokens.api_tokens_token_key",
    "audit_log.audit_log_actor_id_fkey",
    "audit_log.audit_log_workspace_id_fkey",
    "blob_stores.blob_stores_default",
    "blobs.blobs_content_key",
    "blobs.blobs_store_id_fkey",
    "blobs.blobs_workspace_id_fkey",
    "comment_threads.comment_threads_page_fkey",
    "comment_threads.comment_threads_page_key",
    "comments.comments_thread_fkey",
    "done_changes.done_changes_user_id_fkey",
    "dropped_blobs.dropped_blobs_store_id_fkey",
    "files.files_blob_fkey",
    "files.files_created_by_fkey",
    "files.files_page_fkey",
    "groups.groups_workspace_id_fkey",
    "identities.identities_user_id_fkey",
    "identities.identities_user_issuer_key",
    "import_items.import_items_import_fkey",
    "imports.imports_archive_fkey",
    "imports.imports_created_by_fkey",
    "imports.imports_workspace_id_fkey",
    "instance_audit_log.instance_audit_log_actor_id_fkey",
    "invites.invites_accepted_by_fkey",
    "invites.invites_created_by_fkey",
    "invites.invites_page_fkey",
    "invites.invites_token_key",
    "invites.invites_workspace_id_fkey",
    "link_preview_use.link_preview_use_user_id_fkey",
    "link_preview_use.link_preview_use_workspace_id_fkey",
    "link_previews.link_previews_asked_by_fkey",
    "link_previews.link_previews_href_key",
    "link_previews.link_previews_page_fkey",
    "link_previews.link_previews_picture_fkey",
    "membership_rules.membership_rules_member_fkey",
    "memberships.memberships_user_id_fkey",
    "memberships.memberships_workspace_id_fkey",
    "notifications.notifications_comment",
    "notifications.notifications_comment_fkey",
    "notifications.notifications_member_fkey",
    "notifications.notifications_mention",
    "notifications.notifications_page_fkey",
    "page_doc.page_doc_page_fkey",
    "page_doc_client.page_doc_client_doc_fkey",
    "page_doc_damaged.page_doc_damaged_page_fkey",
    "page_doc_unseen.page_doc_unseen_doc_fkey",
    "page_doc_update.page_doc_update_doc_fkey",
    "page_link.page_link_source_fkey",
    "page_link.page_link_target_fkey",
    "page_mentions.page_mentions_page_fkey",
    "page_projection.page_projection_page_fkey",
    "page_revision.page_revision_page_fkey",
    "pages.pages_access_list_fkey",
    "pages.pages_created_by_fkey",
    "pages.pages_parent_fkey",
    "pages.pages_sibling_position_key",
    "pages.pages_space_fkey",
    "pages.pages_space_id_key",
    "pages.pages_trash_root_fkey",
    "pages.pages_trashed_by_fkey",
    "pages.pages_workspace_id_fkey",
    "password_resets.password_resets_created_by_fkey",
    "password_resets.password_resets_user_id_fkey",
    "password_resets.password_resets_user_key",
    "properties.properties_name_key",
    "properties.properties_role_key",
    "properties.properties_workspace_id_fkey",
    "property_options.property_options_property_fkey",
    "property_values.property_values_page_fkey",
    "public_links.public_links_kept_by_fkey",
    "public_links.public_links_made_by_fkey",
    "public_links.public_links_page_fkey",
    "public_links.public_links_page_key",
    "public_links.public_links_secret_key",
    "public_links.public_links_workspace_id_fkey",
    "sessions.sessions_token_key",
    "sessions.sessions_user_id_fkey",
    "spaces.spaces_one_private_per_member",
    "spaces.spaces_owner_fkey",
    "spaces.spaces_team_position_key",
    "spaces.spaces_workspace_id_fkey",
    "sso_attempts.sso_attempts_session_id_fkey",
    "sso_attempts.sso_attempts_user_id_fkey",
    "sso_pending_links.sso_pending_links_session_id_fkey",
    "sso_pending_links.sso_pending_links_user_id_fkey",
    "sso_sessions.sso_sessions_identity_fkey",
    "sso_sessions.sso_sessions_session_id_fkey",
    "token_activity.token_activity_member_fkey",
    "token_activity.token_activity_refused",
    "token_reads.token_reads_member_fkey",
    "workspace_storage.workspace_storage_workspace_id_fkey",
    "workspaces.workspaces_created_by_fkey",
];

/// What a program did stays in the logs when its token is gone, so nothing there refers to the token.
#[tokio::test]
async fn what_is_written_about_a_token_outlives_it() -> Result<()> {
    let db = TestDb::new().await?;
    let to_tokens: Vec<String> = sqlx::query_scalar(
        "SELECT conrelid::regclass::text FROM pg_constraint
          WHERE contype = 'f' AND confrelid = 'api_tokens'::regclass",
    )
    .fetch_all(db.pool())
    .await?;
    assert!(to_tokens.is_empty(), "{to_tokens:?}");
    db.close().await
}

/// Every unique key, unique index and foreign key, as `table.name`. Primary keys are left out: they
/// hold ids that the server makes, or a pair that it checks first.
async fn keys(pool: &PgPool) -> Result<BTreeSet<String>> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT conrelid::regclass::text || '.' || conname FROM pg_constraint
          WHERE connamespace = 'public'::regnamespace AND contype IN ('u', 'f')
         UNION
         SELECT i.indrelid::regclass::text || '.' || c.relname
           FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
          WHERE c.relnamespace = 'public'::regnamespace AND i.indisunique AND NOT i.indisprimary",
    )
    .fetch_all(pool)
    .await?;
    Ok(keys.into_iter().collect())
}

/// If a migration renames a constraint, a clear refusal would silently become a 500. And whoever
/// adds one has to say here whether a client can violate it.
#[tokio::test]
async fn every_key_is_known_or_only_a_bug_can_violate_it() -> Result<()> {
    let db = TestDb::new().await?;
    let listed: Vec<String> = Constraint::KNOWN
        .into_iter()
        .map(|(table, name, _)| format!("{table}.{name}"))
        .chain(ONLY_A_BUG.map(str::to_owned))
        .collect();
    let expected: BTreeSet<String> = listed.iter().cloned().collect();
    assert_eq!(expected.len(), listed.len(), "one is in both lists");
    let found = keys(db.pool()).await?;
    let unlisted: Vec<_> = found.difference(&expected).collect();
    assert!(unlisted.is_empty(), "in neither list: {unlisted:#?}");
    let gone: Vec<_> = expected.difference(&found).collect();
    assert!(gone.is_empty(), "listed, but not in the schema: {gone:#?}");
    db.close().await
}

/// The tables whose keys decide who can read a page or a file.
const ACCESS: [&str; 8] = [
    "access_grants",
    "access_lists",
    "files",
    "invites",
    "page_favorites",
    "page_visits",
    "pages",
    "spaces",
];

/// Their foreign keys and the triggers that Postgres runs at a commit, word for word. The names alone
/// do not say that a list is of the same space as the page, or that what somebody keeps goes away
/// when they leave.
const DEFINITIONS: &[(&str, &str)] = &[
    (
        "access_grants.access_grants_granted_by_fkey",
        "FOREIGN KEY (granted_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "access_grants.access_grants_group_fkey",
        "FOREIGN KEY (workspace_id, group_id) REFERENCES groups(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "access_grants.access_grants_list_fkey",
        "FOREIGN KEY (workspace_id, access_list_id) REFERENCES access_lists(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "access_grants.access_grants_member_fkey",
        "FOREIGN KEY (workspace_id, user_id) REFERENCES memberships(workspace_id, user_id) ON DELETE CASCADE",
    ),
    (
        "access_lists.access_lists_inherits_fkey",
        "FOREIGN KEY (workspace_id, space_id, inherits_from) REFERENCES access_lists(workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "access_lists.access_lists_last_owner_id_fkey",
        "FOREIGN KEY (last_owner_id) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "access_lists.access_lists_nearest_list",
        "CREATE CONSTRAINT TRIGGER access_lists_nearest_list AFTER INSERT OR DELETE OR UPDATE OF id, space_id, page_id, inherits_from ON public.access_lists DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION access_lists_nearest_list()",
    ),
    (
        "access_lists.access_lists_page_fkey",
        "FOREIGN KEY (workspace_id, space_id, page_id) REFERENCES pages(workspace_id, space_id, id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "access_lists.access_lists_space_fkey",
        "FOREIGN KEY (workspace_id, space_id) REFERENCES spaces(workspace_id, id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "access_lists.access_lists_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
    (
        "files.files_blob_fkey",
        "FOREIGN KEY (workspace_id, blob_id) REFERENCES blobs(workspace_id, id)",
    ),
    (
        "files.files_created_by_fkey",
        "FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "files.files_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "invites.invites_accepted_by_fkey",
        "FOREIGN KEY (accepted_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "invites.invites_created_by_fkey",
        "FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "invites.invites_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "invites.invites_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
    (
        "page_favorites.page_favorites_member_fkey",
        "FOREIGN KEY (workspace_id, user_id) REFERENCES memberships(workspace_id, user_id) ON DELETE CASCADE",
    ),
    (
        "page_favorites.page_favorites_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "page_visits.page_visits_member_fkey",
        "FOREIGN KEY (workspace_id, user_id) REFERENCES memberships(workspace_id, user_id) ON DELETE CASCADE",
    ),
    (
        "page_visits.page_visits_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "pages.pages_access_list_fkey",
        "FOREIGN KEY (workspace_id, space_id, access_list_id) REFERENCES access_lists(workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_count_anew",
        "CREATE TRIGGER pages_count_anew BEFORE INSERT OR UPDATE OF parent_id, space_id, access_list_id ON public.pages FOR EACH STATEMENT EXECUTE FUNCTION pages_count_anew()",
    ),
    (
        "pages.pages_created_by_fkey",
        "FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "pages.pages_nearest_list_changed",
        "CREATE CONSTRAINT TRIGGER pages_nearest_list_changed AFTER UPDATE OF parent_id, space_id, access_list_id ON public.pages DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN ((((old.parent_id IS DISTINCT FROM new.parent_id) OR (old.space_id IS DISTINCT FROM new.space_id)) OR (old.access_list_id IS DISTINCT FROM new.access_list_id))) EXECUTE FUNCTION pages_nearest_list()",
    ),
    (
        "pages.pages_nearest_list_new",
        "CREATE CONSTRAINT TRIGGER pages_nearest_list_new AFTER INSERT ON public.pages DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pages_nearest_list()",
    ),
    (
        "pages.pages_new_search_version",
        "CREATE TRIGGER pages_new_search_version BEFORE UPDATE OF title, other_names, icon, space_id, access_list_id, trashed_at, created_by, updated_at ON public.pages FOR EACH ROW WHEN (((((((((old.title IS DISTINCT FROM new.title) OR (old.other_names IS DISTINCT FROM new.other_names)) OR (old.icon IS DISTINCT FROM new.icon)) OR (old.space_id IS DISTINCT FROM new.space_id)) OR (old.access_list_id IS DISTINCT FROM new.access_list_id)) OR (old.trashed_at IS DISTINCT FROM new.trashed_at)) OR (old.created_by IS DISTINCT FROM new.created_by)) OR (old.updated_at IS DISTINCT FROM new.updated_at))) EXECUTE FUNCTION pages_new_search_version()",
    ),
    (
        "pages.pages_parent_fkey",
        "FOREIGN KEY (workspace_id, space_id, parent_id) REFERENCES pages(workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_space_fkey",
        "FOREIGN KEY (workspace_id, space_id) REFERENCES spaces(workspace_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_trash_root_fkey",
        "FOREIGN KEY (workspace_id, trash_root_id) REFERENCES pages(workspace_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_trashed_by_fkey",
        "FOREIGN KEY (trashed_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "pages.pages_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
    (
        "spaces.spaces_owner_fkey",
        "FOREIGN KEY (workspace_id, owner_id) REFERENCES memberships(workspace_id, user_id) ON DELETE SET NULL (owner_id)",
    ),
    (
        "spaces.spaces_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
];

#[tokio::test]
async fn the_keys_that_access_rests_on_say_what_they_should() -> Result<()> {
    let db = TestDb::new().await?;
    let found: Vec<(String, String)> = sqlx::query_as(
        "SELECT * FROM (
           SELECT conrelid::regclass::text || '.' || conname AS name, pg_get_constraintdef(oid)
             FROM pg_constraint WHERE contype = 'f' AND conrelid::regclass::text = ANY($1)
           UNION ALL
           SELECT tgrelid::regclass::text || '.' || tgname, pg_get_triggerdef(oid)
             FROM pg_trigger
            WHERE NOT tgisinternal AND tgenabled = 'O' AND tgrelid::regclass::text = ANY($1)
         ) AS found ORDER BY name COLLATE \"C\"",
    )
    .bind(ACCESS.as_slice())
    .fetch_all(db.pool())
    .await?;
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(name, definition)| (name.as_str(), definition.as_str()))
        .collect();
    assert_eq!(found, DEFINITIONS);
    db.close().await
}
