//! A new version of the server on a database that an older one has left.
//!
//! `scripts/dev/ship-migrations.sh` writes `crates/e2e/shipped/` once a release is out: the checksums of
//! its migrations, which never change again, and the data of a small server with their schema.

mod there;

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use zettel_api::InstanceRole;
use zettel_e2e::{Settings, shipped};
use zettel_test_support::{TestDb, migrations};

use there::There;

/// How much of a server the program had filled when it wrote a data file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filled {
    /// People, workspaces and the tree of pages: the tables that there were when pages had no text yet.
    Tree,
    /// Everything that a server of that version writes, as `zettel_e2e::shipped` names it.
    Everything,
}

impl Filled {
    /// The titles of the pages that the member of the first workspace sees, sorted.
    fn titles(self) -> &'static [&'static str] {
        match self {
            Self::Tree => &[
                "Budget",
                "Diary",
                "Minutes",
                "Notes for Gus",
                "Plan",
                "Salaries",
            ],
            Self::Everything => &[
                "Budget",
                "Diary",
                "Imported from Trilium",
                "Minutes",
                "Notes for Gus",
                "Packing list",
                "Pancakes",
                "Plan",
                "Recipes",
                "Salaries",
            ],
        }
    }
}

/// The data of a small server.
struct Shipped {
    /// The last migration that it had.
    last: i64,
    data: &'static str,
    filled: Filled,
}

const DATA: &[Shipped] = &[
    Shipped {
        last: 20_261_226_000_400,
        data: include_str!("../../shipped/20261226000400.sql"),
        filled: Filled::Tree,
    },
    Shipped {
        last: 20_261_228_008_000,
        data: include_str!("../../shipped/20261228008000.sql"),
        filled: Filled::Everything,
    },
];

/// Tables of a data file that have no rows, by its last migration, each with why no server of that version can have
/// one there. Every other table has rows, and a table that is here has none: the test fails both ways.
const NEVER_WRITTEN: &[(i64, &str, &str)] = &[
    (
        20_261_228_008_000,
        "notifications",
        "the table is there since 0.1.0, and up to 0.1.1 nothing tells anybody of a comment or a mention",
    ),
    (
        20_261_228_008_000,
        "page_mentions",
        "the table is there since 0.1.0, and up to 0.1.1 nothing reads the mentions out of the text of a page",
    ),
];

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
        let kept = DATA.iter().any(|kept| kept.last == *version);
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

/// The people of `World` find what they had: passwords, sessions, tokens and pages, and what is on the pages if the
/// data has that.
async fn everything_is_there(
    server: &zettel_e2e::Server,
    db: &TestDb,
    filled: Filled,
) -> Result<()> {
    let (member, me) = there::sign_in(server, "member-a").await?;
    ensure!(me.instance_role == InstanceRole::User, "{me:?}");
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("{me:?}");
    };
    let titles = member.member_of(workspace.id).titles().await?;
    ensure!(titles == filled.titles(), "{titles:?}");
    let sessions = "SELECT id::text FROM sessions WHERE expires_at = '2100-01-01'";
    let sessions = db.texts(sessions, &[]).await?;
    ensure!(!sessions.is_empty(), "everybody was signed out");
    let wrong = "SELECT id::text FROM pages_with_wrong_list";
    ensure!(db.texts(wrong, &[]).await?.is_empty(), "wrong access lists");
    match filled {
        Filled::Tree => Ok(()),
        Filled::Everything => {
            let missing = There::new(server, db).await?.missing().await;
            ensure!(missing.is_empty(), "not as it was: {missing:#?}");
            Ok(())
        }
    }
}

/// The names of the tables with nothing in them, sorted.
async fn empty_tables(db: &TestDb) -> Result<Vec<String>> {
    db.run("ANALYZE", &[]).await?;
    let sql = "SELECT relname::text FROM pg_class
                WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' AND reltuples = 0
                ORDER BY relname";
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

/// What a data file has before any server reads it: rows in every table but those that [`NEVER_WRITTEN`] names for
/// it.
async fn expect_filled(db: &TestDb, small: &Shipped) -> Result<()> {
    let version = small.last;
    let listed = NEVER_WRITTEN.iter().filter(|(of, ..)| *of == version);
    let mut listed: Vec<&str> = listed.map(|(_, table, _)| *table).collect();
    listed.sort_unstable();
    let empty = empty_tables(db).await?;
    ensure!(
        empty == listed,
        "{version} has no rows in {empty:?}, and NEVER_WRITTEN says that of {listed:?}"
    );
    Ok(())
}

#[tokio::test]
async fn data_of_every_shipped_version_is_still_there_after_an_upgrade() -> Result<()> {
    for small in DATA {
        let version = small.last;
        let db = TestDb::left_at(Some(version)).await?;
        db.load(small.data).await?;
        expect_filled(&db, small).await?;
        // The key that the small server sealed with: without it nobody can say whether what is sealed still opens.
        let settings =
            || anyhow::Ok(Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY));
        let server = settings()?.start().await?;
        let there = everything_is_there(&server, &db, small.filled).await;
        there.with_context(|| format!("from {version}"))?;
        // It is as good as new: the next start finds nothing to do.
        server.stop().await?;
        let server = settings()?.start().await?;
        everything_is_there(&server, &db, small.filled).await?;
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
