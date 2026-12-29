//! What the hourly clean-up deletes. Every kind of row has a test that one in use stays.

use anyhow::Result;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{ISSUER, World};

use crate::support::world;

/// Runs statements that change one row each, for `id`.
async fn each(test_db: &TestDb, statements: &[&'static str], id: &str) -> Result<()> {
    for sql in statements {
        assert_eq!(test_db.run(sql, &[id]).await?, 1, "{sql}");
    }
    Ok(())
}

/// The first column of `sql`, sorted.
async fn left(test_db: &TestDb, sql: &'static str) -> Result<Vec<String>> {
    let rows = test_db.texts(sql, &[]).await?;
    let mut rows: Vec<String> = rows.into_iter().flatten().collect();
    rows.sort();
    Ok(rows)
}

#[tokio::test]
async fn a_session_stays_until_it_lets_nobody_in() -> Result<()> {
    let (test_db, world, db) = world().await?;
    test_db.run("DELETE FROM sessions", &[]).await?;
    let add = "INSERT INTO sessions (id, user_id, token_sha256, last_seen_at, expires_at, user_agent)
               SELECT gen_random_uuid(), $1::uuid, sha256(name::bytea), now() - idle, now() + left_, name
                 FROM (VALUES ('new', interval '0', interval '180 days'),
                              ('seldom used', '29 days 23 hours', '1 day'),
                              ('nearly over', '1 day', '1 minute'),
                              ('forgotten', '30 days', '1 day'),
                              ('over', '0', '0')) AS made(name, idle, left_)";
    let member = world.a.member.id.0.to_string();
    assert_eq!(test_db.run(add, &[&member]).await?, 5);
    db.clean_up().await;
    let names = left(&test_db, "SELECT user_agent FROM sessions").await?;
    assert_eq!(names, ["nearly over", "new", "seldom used"]);
    test_db.close().await
}

#[tokio::test]
async fn a_reset_link_stays_until_it_expires() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let add = "INSERT INTO password_resets (token_sha256, user_id, expires_at)
               VALUES (sha256('over'), $1::uuid, now())";
    each(&test_db, &[add], &world.a.member.id.0.to_string()).await?;
    db.clean_up().await;
    let links = left(&test_db, "SELECT user_id::text FROM password_resets").await?;
    assert_eq!(links, [world.outsider.id.0.to_string()]);
    test_db.close().await
}

#[tokio::test]
async fn an_invite_stays_while_somebody_can_see_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    test_db.run("DELETE FROM invites", &[]).await?;
    let add =
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, expires_at, accepted_at)
               SELECT $1::uuid, gen_random_uuid(), sha256(name::bytea), 'member', name, now() - ago,
                      accepted
                 FROM (VALUES ('pending', interval '-1 minute', NULL::timestamptz),
                              ('can be renewed', '29 days 23 hours', NULL),
                              ('accepted', '90 days', now() - interval '91 days'),
                              ('over', '30 days', NULL)) AS made(name, ago, accepted)";
    let workspace = world.a.id.0.to_string();
    assert_eq!(test_db.run(add, &[&workspace]).await?, 4);
    db.clean_up().await;
    let labels = left(&test_db, "SELECT label FROM invites").await?;
    assert_eq!(labels, ["accepted", "can be renewed", "pending"]);
    test_db.close().await
}

#[tokio::test]
async fn a_connection_under_way_stays_until_its_time_is_up() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (busy, gone) = (&world.a.member, &world.a.guest);
    for actor in [busy, gone] {
        actor.is_connecting(test_db.pool(), ISSUER).await?;
    }
    let expire = [
        "UPDATE sso_attempts SET expires_at = now() WHERE user_id = $1::uuid",
        "UPDATE sso_pending_links SET expires_at = now() WHERE user_id = $1::uuid",
    ];
    each(&test_db, &expire, &gone.id.0.to_string()).await?;
    db.clean_up().await;
    let busy = [busy.id.0.to_string()];
    let attempts = left(&test_db, "SELECT user_id::text FROM sso_attempts").await?;
    assert_eq!(attempts, busy);
    let questions = left(&test_db, "SELECT user_id::text FROM sso_pending_links").await?;
    assert_eq!(questions, busy);
    test_db.close().await
}

/// Neither log loses a line, however old.
#[tokio::test]
async fn nothing_else_is_deleted() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let old = [
        "INSERT INTO audit_log (workspace_id, id, action, at, via)
         VALUES ($1::uuid, gen_random_uuid(), 'token_revoked', '2001-01-01', 'session')",
        "INSERT INTO instance_audit_log (id, action, at)
         VALUES ($1::uuid, 'password_reset', '2001-01-01')",
    ];
    each(&test_db, &old, &world.a.id.0.to_string()).await?;
    let all =
        "SELECT c.relname || ' ' || query_to_xml(format('SELECT count(*) FROM %I', c.relname),
                      true, true, '')::text
                 FROM pg_class c
                WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'";
    let before = left(&test_db, all).await?;
    db.clean_up().await;
    assert_eq!(left(&test_db, all).await?, before);
    test_db.close().await
}

#[tokio::test]
async fn many_rows_go_at_once_and_one_in_use_is_not_waited_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let World { a, .. } = world;
    let add = "INSERT INTO sessions (id, user_id, token_sha256, expires_at)
               SELECT gen_random_uuid(), $1::uuid, sha256(n::text::bytea), now()
                 FROM generate_series(1, 2500) n";
    let member = a.member.id.0.to_string();
    test_db.run(add, &[&member]).await?;
    let over = "SELECT 'over' FROM sessions WHERE expires_at <= now()";
    let mut other = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM sessions WHERE token_sha256 = sha256('7') FOR KEY SHARE")
        .execute(&mut *other)
        .await?;
    tokio::time::timeout(std::time::Duration::from_secs(5), db.clean_up()).await?;
    assert_eq!(left(&test_db, over).await?.len(), 1);
    other.rollback().await?;
    db.clean_up().await;
    assert_eq!(left(&test_db, over).await?.len(), 0);
    test_db.close().await
}

#[tokio::test]
async fn one_kind_of_row_that_cannot_go_does_not_keep_the_others() -> Result<()> {
    let (test_db, _world, db) = world().await?;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'no'; END $$;
         CREATE TRIGGER refuse BEFORE DELETE ON sessions FOR EACH ROW EXECUTE FUNCTION refuse();
         UPDATE sessions SET expires_at = now();
         UPDATE password_resets SET expires_at = now()",
    )
    .execute(test_db.pool())
    .await?;
    db.clean_up().await;
    assert!(
        !left(&test_db, "SELECT id::text FROM sessions")
            .await?
            .is_empty()
    );
    let links = left(&test_db, "SELECT user_id::text FROM password_resets").await?;
    assert!(links.is_empty(), "{links:?}");
    test_db.close().await
}

#[tokio::test]
async fn what_programs_did_stays_for_ninety_days() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ids = [world.a.id.0, world.a.member.id.0].map(|id| id.to_string());
    let ids = [ids[0].as_str(), ids[1].as_str()];
    let lines = "INSERT INTO token_activity (workspace_id, id, user_id, token_id, token_name, via, operation, at)
                 SELECT $1::uuid, uuidv7(), $2::uuid, uuidv7(), 'Script', 'rest', name, now() - ago
                   FROM (VALUES ('new', interval '0'), ('kept', '89 days 23 hours'), ('over', '90 days'))
                          AS made(name, ago)";
    assert_eq!(test_db.run(lines, &ids).await?, 3);
    let reads = "INSERT INTO token_reads (workspace_id, token_id, day, user_id, token_name, pages)
                 SELECT $1::uuid, uuidv7(), (now() AT TIME ZONE 'UTC')::date - ago, $2::uuid, 'Script', ago
                   FROM unnest(ARRAY[0, 89, 90, 200]) AS ago";
    assert_eq!(test_db.run(reads, &ids).await?, 4);
    db.clean_up().await;
    let left_lines = left(&test_db, "SELECT operation FROM token_activity").await?;
    assert_eq!(left_lines, ["kept", "new"]);
    let days = left(&test_db, "SELECT pages::text FROM token_reads").await?;
    assert_eq!(days, ["0", "89"]);
    test_db.close().await
}

#[tokio::test]
async fn what_the_assistant_used_is_counted_for_four_hundred_days() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ids = [world.a.id.0, world.a.member.id.0].map(|id| id.to_string());
    let ids = [ids[0].as_str(), ids[1].as_str()];
    let days = "INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted)
                SELECT $1::uuid, $2::uuid, uuidv7(), (now() AT TIME ZONE 'UTC')::date - ago, ago
                  FROM unnest(ARRAY[0, 399, 400, 900]) AS ago";
    assert_eq!(test_db.run(days, &ids).await?, 4);
    db.clean_up().await;
    let days = left(&test_db, "SELECT counted::text FROM ai_usage").await?;
    assert_eq!(days, ["0", "399"]);
    test_db.close().await
}
