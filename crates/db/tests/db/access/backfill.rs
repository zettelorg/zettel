//! What the migration gives workspaces that were there before pages.

use std::collections::BTreeSet;

use anyhow::Result;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use zettel_test_support::fixtures::World;
use zettel_test_support::{MIGRATOR, TestDb};

const PAGES: i64 = 20_261_226_000_200;

/// An empty database with every migration before the one that adds pages.
async fn before_pages() -> Result<TestDb> {
    let db = TestDb::new().await?;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(db.pool())
        .await?;
    let earlier = MIGRATOR.iter().filter(|step| step.version < PAGES);
    let earlier = Migrator::with_migrations(earlier.cloned().collect());
    earlier.run(db.pool()).await?;
    Ok(db)
}

/// Every grant of a workspace, with the space it is for: `team General: owner-a@example.org 40`.
async fn grants(pool: &PgPool, slug: &str) -> Result<BTreeSet<String>> {
    let lines: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws(' ', s.kind, s.name || ':', coalesce(u.email, 'everyone'), g.level)
           FROM workspaces w
           JOIN spaces s ON s.workspace_id = w.id
           JOIN access_lists l ON l.workspace_id = w.id AND l.space_id = s.id
           JOIN access_grants g ON g.workspace_id = w.id AND g.access_list_id = l.id
           LEFT JOIN users u ON u.id = g.user_id
          WHERE w.slug = $1 AND l.page_id IS NULL AND l.inherits_from IS NULL
            AND g.group_id IS NULL AND (s.kind = 'team' OR s.owner_id = g.user_id)",
    )
    .bind(slug)
    .fetch_all(pool)
    .await?;
    let count = lines.len();
    let lines = BTreeSet::from_iter(lines);
    assert_eq!(lines.len(), count, "a grant is there twice");
    Ok(lines)
}

#[tokio::test]
async fn existing_workspaces_get_the_spaces_that_new_ones_have() -> Result<()> {
    let db = before_pages().await?;
    let world = World::create(&db).await?;
    MIGRATOR.run(db.pool()).await?;
    for slug in [&world.a.slug, &world.b.slug] {
        let expected = [
            "team General: everyone 30".to_owned(),
            "team General: both@example.org 40".to_owned(),
            format!("team General: owner-{slug}@example.org 40"),
            "private Private: both@example.org 40".to_owned(),
            format!("private Private: owner-{slug}@example.org 40"),
            format!("private Private: admin-{slug}@example.org 40"),
            format!("private Private: member-{slug}@example.org 40"),
        ];
        assert_eq!(grants(db.pool(), slug).await?, BTreeSet::from(expected));
    }
    let counts: Vec<i64> = sqlx::query_scalar(
        "SELECT count(*) FROM spaces UNION ALL SELECT count(*) FROM access_lists
         UNION ALL SELECT count(*) FROM access_grants",
    )
    .fetch_all(db.pool())
    .await?;
    assert_eq!(counts, [10, 10, 14], "spaces, lists and grants");
    db.close().await
}
