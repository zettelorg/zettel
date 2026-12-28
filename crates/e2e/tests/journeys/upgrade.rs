//! A new version of the server on a database that an older one has left.
//!
//! `scripts/dev/ship-migrations.sh` writes `crates/e2e/shipped/` once a release is out: the checksums of
//! its migrations, which never change again, and the data of a small server with their schema.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{InstanceRole, LoginRequest, Me, SessionKind, WorkspaceId};
use zettel_e2e::{Person, Settings, typed};
use zettel_test_support::fixtures::PASSWORD;
use zettel_test_support::{TestDb, migrations};

/// The data of small servers, by the last migration that each had.
const DATA: &[(i64, &str)] = &[(
    20_261_226_000_400,
    include_str!("../../shipped/20261226000400.sql"),
)];

/// As `sha384sum` writes them. Empty until something is shipped.
const SHIPPED: &str = include_str!("../../shipped/migrations.sha384");

/// What is wrong with the migrations of today, for somebody who has the shipped ones.
fn edited(shipped: &str, today: &BTreeMap<i64, String>) -> Result<Vec<i64>> {
    let mut edited = Vec::new();
    for line in shipped.lines() {
        let (checksum, file) = line.split_once("  migrations/").context("no file")?;
        let (version, _) = file.split_once('_').context("no version")?;
        let version = version.parse()?;
        if today.get(&version).map(String::as_str) != Some(checksum) {
            edited.push(version);
        }
    }
    Ok(edited)
}

#[test]
fn a_migration_that_has_shipped_is_never_edited() -> Result<()> {
    let today: BTreeMap<i64, String> = migrations().collect();
    let edited_now = edited(SHIPPED, &today)?;
    assert!(
        edited_now.is_empty(),
        "these have shipped, and are different now: {edited_now:?}. Every server that ran one refuses to \
         start. Undo the edit, and write a new migration"
    );
    let last = SHIPPED.lines().count().checked_sub(1);
    if let Some((version, _)) = last.and_then(|last| today.iter().nth(last)) {
        let kept = DATA.iter().any(|(kept, _)| kept == version);
        assert!(kept, "there is no data for {version}, which has shipped");
    }

    // The same check with one that was edited, and one that is gone.
    let line = |version, checksum: &str| format!("{checksum}  migrations/{version}_a.sql\n");
    let (first, checksum) = today.first_key_value().context("no migrations")?;
    let shipped = [
        line(*first, checksum),
        line(*first, "beef"),
        line(7, "beef"),
    ]
    .concat();
    assert_eq!(edited(&shipped, &today)?, [*first, 7]);
    Ok(())
}

/// The people of `World` find what they had: passwords, sessions, tokens and pages.
async fn everything_is_there(server: &zettel_e2e::Server, db: &TestDb) -> Result<()> {
    let member = Person::stranger(server.url())?;
    let login = LoginRequest {
        email: typed("member-a@example.org")?,
        password: typed(PASSWORD)?,
        kind: SessionKind::Browser,
    };
    let me: Me = member.call("start_session", &[]).body(&login).get().await?;
    ensure!(me.instance_role == InstanceRole::User, "{me:?}");
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("{me:?}");
    };
    let id: WorkspaceId = workspace.id;
    let titles = member.member_of(id).titles().await?;
    let expected = [
        "Budget",
        "Diary",
        "Minutes",
        "Notes for Gus",
        "Plan",
        "Salaries",
    ];
    ensure!(titles == expected, "{titles:?}");
    let sessions = "SELECT id::text FROM sessions WHERE expires_at = '2100-01-01'";
    let sessions = db.texts(sessions, &[]).await?;
    ensure!(!sessions.is_empty(), "everybody was signed out");
    let wrong = "SELECT id::text FROM pages_with_wrong_list";
    ensure!(db.texts(wrong, &[]).await?.is_empty(), "wrong access lists");
    Ok(())
}

/// The names of the tables with nothing in them.
async fn empty_tables(db: &TestDb) -> Result<Vec<String>> {
    db.run("ANALYZE", &[]).await?;
    let sql = "SELECT relname::text FROM pg_class
                WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' AND reltuples = 0";
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

#[tokio::test]
async fn data_of_every_shipped_version_is_still_there_after_an_upgrade() -> Result<()> {
    for (version, data) in DATA {
        let db = TestDb::left_at(Some(*version)).await?;
        db.load(data).await?;
        let empty = empty_tables(&db).await?;
        ensure!(empty.is_empty(), "{version} has no rows in {empty:?}");
        let server = Settings::new(&db.url())?.start().await?;
        let there = everything_is_there(&server, &db).await;
        there.with_context(|| format!("from {version}"))?;
        // It is as good as new: the next start finds nothing to do.
        server.stop().await?;
        let server = Settings::new(&db.url())?.start().await?;
        everything_is_there(&server, &db).await?;
        server.stop().await?;
        db.close().await?;
    }
    Ok(())
}

/// Whichever migration was the last one, also when an upgrade was interrupted between two.
#[tokio::test]
async fn a_server_goes_on_from_every_migration() -> Result<()> {
    let versions: Vec<i64> = migrations().map(|(version, _)| version).collect();
    let applied = "SELECT version::text FROM _sqlx_migrations WHERE success ORDER BY version";
    for left_at in std::iter::once(None).chain(versions.iter().copied().map(Some)) {
        let db = TestDb::left_at(left_at).await?;
        let server = Settings::new(&db.url())?.start().await?;
        server.setup_token().await?;
        let applied = db.texts(applied, &[]).await?.into_iter().flatten();
        let applied: Vec<i64> = applied.map(|it| it.parse()).collect::<Result<_, _>>()?;
        assert_eq!(applied, versions, "from {left_at:?}");
        server.stop().await?;
        db.close().await?;
    }
    Ok(())
}

/// Somebody starts the old version again after an upgrade, or one with an edited migration.
#[tokio::test]
async fn a_database_that_does_not_fit_is_left_alone() -> Result<()> {
    let newer =
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (99991231000000, 'from the future', TRUE, '', 0)";
    let edited = "UPDATE _sqlx_migrations SET checksum = 'beef'
                   WHERE version = (SELECT max(version) FROM _sqlx_migrations)";
    for (change, why) in [(newer, "99991231000000"), (edited, "has been modified")] {
        let db = TestDb::new().await?;
        db.run(change, &[]).await?;
        let refused = Settings::new(&db.url())?.run(&[]).await?;
        assert_eq!(refused.code, 1, "{refused:?}");
        assert!(refused.err.contains("applying migrations"), "{refused:?}");
        assert!(refused.err.contains(why), "{refused:?}");
        db.close().await?;
    }
    Ok(())
}

/// People of a server that never kept how somebody was let in. It is found out from what is there.
const PEOPLE: &str = "
    INSERT INTO workspaces (id, name, slug) SELECT gen_random_uuid(), 'Family', 'family';
    INSERT INTO users (id, email, display_name, created_at)
      SELECT gen_random_uuid(), name || '@example.org', name, '2026-12-01'
        FROM unnest(ARRAY['member', 'once_member', 'guest', 'once_guest', 'promoted_once', 'recovered', 'by_themselves',
                          'later_guest', 'by_group', 'by_group_member', 'raised', 'sso_guest', 'unknown']) AS name;
    INSERT INTO memberships (workspace_id, user_id, role, joined_at)
      SELECT w.id, u.id, p.role, p.at::timestamptz
        FROM workspaces w, (VALUES ('member', 'member', '2026-12-01'), ('guest', 'guest', '2026-12-01'),
                                   ('later_guest', 'guest', '2026-12-02'), ('by_group', 'guest', '2026-12-02'))
             AS p (name, role, at) JOIN users u ON u.display_name = p.name;
    INSERT INTO instance_audit_log (id, actor_id, action, subject_id)
      SELECT gen_random_uuid(), id, 'sso_account_created', id FROM users
       WHERE display_name IN ('by_themselves', 'later_guest', 'by_group', 'by_group_member', 'raised', 'sso_guest');
    INSERT INTO audit_log (workspace_id, id, action, subject_id, detail, at, via)
      SELECT w.id, gen_random_uuid(), p.action, u.id, p.detail, p.at::timestamptz, 'session'
        FROM workspaces w, (VALUES ('once_member', 'member_joined', 'member', '2026-12-01'),
                                   ('once_guest', 'member_joined', 'guest', '2026-12-01'),
                                   ('promoted_once', 'member_joined', 'guest', '2026-12-01'),
                                   ('promoted_once', 'member_role_changed', 'guest → member', '2026-12-02'),
                                   ('recovered', 'member_joined', 'guest', '2026-12-01'),
                                   ('recovered', 'owner_recovered', NULL, '2026-12-02'),
                                   ('later_guest', 'member_joined', 'guest', '2026-12-02'),
                                   ('by_group', 'member_joined_by_group', 'guest (staff=family:guest)', '2026-12-02'),
                                   ('by_group_member', 'member_joined_by_group', 'member (all=family:member)', '2026-12-02'),
                                   ('raised', 'member_joined_by_group', 'guest', '2026-12-02'),
                                   ('raised', 'member_role_changed_by_group', 'guest → member (x=family:member:follow)',
                                    '2026-12-03'),
                                   ('sso_guest', 'member_joined', 'guest', '2026-12-01'))
             AS p (name, action, detail, at) JOIN users u ON u.display_name = p.name;";

#[tokio::test]
async fn an_older_server_has_let_in_whom_it_would_let_in_today() -> Result<()> {
    let db = TestDb::left_at(Some(20_261_228_001_200)).await?;
    db.load(PEOPLE).await?;
    let migrated = Settings::new(&db.url())?.run(&["migrate"]).await?;
    assert_eq!(migrated.code, 0, "{migrated:?}");
    let kept = "SELECT concat_ws(' ', display_name, let_in) FROM users ORDER BY 1";
    let kept: Vec<String> = db.texts(kept, &[]).await?.into_iter().flatten().collect();
    assert_eq!(
        kept,
        [
            "by_group",
            "by_group_member as_member",
            "by_themselves by_provider",
            "guest",
            "later_guest by_provider",
            "member as_member",
            "once_guest",
            "once_member as_member",
            "promoted_once as_member",
            "raised as_member",
            "recovered as_member",
            "sso_guest",
            "unknown",
        ]
    );
    let made = db
        .texts("SELECT made_by_admin::text FROM workspaces", &[])
        .await?;
    assert_eq!(made, [Some("true".to_owned())]);
    db.close().await
}
