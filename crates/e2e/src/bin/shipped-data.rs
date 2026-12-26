//! Writes the data of a small server to standard output, as SQL for the schema as it is now.
//! `scripts/dev/ship-migrations.sh` keeps it for `tests/journeys/upgrade.rs`.

use std::process::Stdio;

use anyhow::{Result, ensure};
use tokio::process::Command;
use zettel_test_support::TestDb;
use zettel_test_support::container::POSTGRES_TAG;
use zettel_test_support::fixtures::{ISSUER, PageWorld, World};

/// What the fixtures have no use for, and what would be over by the time that the data is read.
const THE_REST: [&str; 4] = [
    "INSERT INTO instance_audit_log (id, actor_id, action, subject_id)
     SELECT gen_random_uuid(), id, 'instance_claimed', id FROM users WHERE instance_role = 'admin'",
    "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail, via)
     SELECT workspace_id, gen_random_uuid(), user_id, 'group_created', user_id, 'Friends',
            'session'
       FROM memberships WHERE role = 'owner'",
    "UPDATE sessions SET expires_at = '2100-01-01', last_seen_at = '2100-01-01'",
    "UPDATE api_tokens SET expires_at = '2100-01-01'",
];

async fn fill(db: &TestDb) -> Result<()> {
    let world = World::create(db).await?;
    PageWorld::create(db, &world.a).await?;
    let guest = &world.a.guest;
    guest.connect(db.pool(), ISSUER, Some("admins")).await?;
    guest.began_at(db.pool(), ISSUER).await?;
    guest.is_connecting(db.pool(), ISSUER).await?;
    for sql in THE_REST {
        ensure!(db.run(sql, &[]).await? > 0, "it changed nothing: {sql}");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let db = TestDb::new().await?;
    fill(&db).await?;
    // What comes after it is for our driver.
    let url = db.url();
    let url = url.split_once('?').map_or(url.as_str(), |(url, _)| url);
    let dumped = Command::new("docker")
        .args(["run", "--rm", "--network", "host"])
        .arg(format!("postgres:{POSTGRES_TAG}"))
        .args(["pg_dump", "--data-only", "--disable-triggers", "--inserts"])
        .args(["--exclude-table=_sqlx_migrations", url])
        .stdin(Stdio::null())
        .status()
        .await?;
    ensure!(dumped.success(), "pg_dump: {dumped}");
    db.close().await
}
