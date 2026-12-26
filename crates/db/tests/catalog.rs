//! Reads the schema back from Postgres and holds every table to the rules that keep workspaces
//! apart. A migration that breaks one fails here, not in a review.

use anyhow::Result;
use sqlx::PgPool;
use zettel_db::Constraint;
use zettel_test_support::TestDb;

/// Tables whose rows belong to the server or to a person, not to a workspace.
const GLOBAL: [&str; 8] = [
    "_sqlx_migrations",
    "identities",
    "instance_audit_log",
    "instance_settings",
    "password_resets",
    "sessions",
    "users",
    "workspaces",
];

/// Tables whose rows belong to one workspace.
const TENANT: [&str; 6] = [
    "api_tokens",
    "audit_log",
    "group_members",
    "groups",
    "invites",
    "memberships",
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
            "CREATE TABLE pages (workspace_id UUID NOT NULL, parent_id UUID);
             CREATE INDEX pages_parent ON pages (workspace_id, parent_id)",
            "pages_parent: starts with workspace_id, see the pages migration",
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

/// Tables that are planned but not made yet. Their constraints are listed in `Constraint` already.
const PLANNED: [&str; 3] = ["access_grants", "page_favorites", "page_visits"];

/// If a migration renames a constraint, a clear refusal would silently become a 500.
#[tokio::test]
async fn every_listed_constraint_exists() -> Result<()> {
    let db = TestDb::new().await?;
    for (table, name, _) in Constraint::KNOWN {
        // A unique index without a constraint reports its own name in the same place.
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_constraint
                             WHERE conrelid = to_regclass($1) AND conname = $2)
                 OR EXISTS (SELECT 1 FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
                             WHERE i.indrelid = to_regclass($1) AND i.indisunique
                               AND c.relname = $2)",
        )
        .bind(table)
        .bind(name)
        .fetch_one(db.pool())
        .await?;
        let planned = PLANNED.contains(&table);
        assert_eq!(
            exists, !planned,
            "{table}.{name}: take it out of PLANNED once it exists"
        );
    }
    db.close().await
}
