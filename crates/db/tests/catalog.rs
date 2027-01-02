//! Reads the schema back from Postgres and holds every table to the rules that keep workspaces
//! apart. A migration that breaks one fails here, not in a review.

use std::collections::BTreeSet;

use anyhow::Result;
use sqlx::PgPool;
use zettel_db::Constraint;
use zettel_test_support::TestDb;

use self::only_a_bug::ONLY_A_BUG;

#[path = "catalog/only_a_bug.rs"]
mod only_a_bug;
#[path = "catalog/sealed.rs"]
mod sealed;

/// Tables whose rows belong to the server or to a person, not to a workspace.
const GLOBAL: [&str; 30] = [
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
    "meaning_models",
    "password_resets",
    // What the sign-in provider says by itself about people, who are in any workspace or none.
    "scim_access",
    "scim_groups",
    "scim_members",
    "scim_people",
    // What the server seals with one of them is in tables of both kinds.
    "secret_keys",
    "server_writer",
    "sessions",
    "sso_app_sign_ins",
    "sso_attempts",
    "sso_disconnected",
    "sso_given_up",
    // As they are in the settings, also for workspaces that there are not.
    "sso_group_rules",
    "sso_pending_links",
    "sso_refresh_tokens",
    // For workspaces that there need not be.
    "sso_rules",
    "sso_sessions",
    "sso_watch",
    "users",
    "workspaces",
];

/// Tables whose rows belong to one workspace.
const TENANT: [&str; 58] = [
    "access_grants",
    "access_lists",
    "ai_agreements",
    "ai_connection_workspaces",
    "ai_conversations",
    "ai_lookups",
    "ai_sources",
    "ai_turns",
    "ai_usage",
    "ai_workspaces",
    "api_tokens",
    "audit_log",
    "blob_chunks",
    "blobs",
    "comment_marks_left",
    "comment_threads",
    "comments",
    "database_columns",
    "database_views",
    "databases",
    "deleted_option_pages",
    "deleted_options",
    "files",
    "group_members",
    "groups",
    "import_items",
    "imports",
    "invites",
    "link_preview_use",
    "link_previews",
    "meaning_done",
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
    "page_meaning",
    "page_mentions",
    "page_projection",
    "page_revision",
    "page_visits",
    "pages",
    "properties",
    "property_options",
    "property_values",
    "public_links",
    "search_again",
    "spaces",
    "taken_values",
    "token_activity",
    "token_activity_values",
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
    problems.extend(found_by_key::key_without_index(pool).await?);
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
        (
            "DROP INDEX properties_home",
            "properties: no index finds the rows of properties_home_fkey",
        ),
        (
            "DROP INDEX spaces_owner",
            "spaces: no index finds the rows of spaces_owner_fkey",
        ),
        (
            "CREATE INDEX blobs_store ON blobs (store_id)",
            "blobs.blobs_store_id_fkey: an index finds its rows now, so take it off the list",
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

#[path = "catalog/access.rs"]
mod access;

#[path = "catalog/accounts.rs"]
mod accounts;

#[path = "catalog/found_by_key.rs"]
mod found_by_key;
