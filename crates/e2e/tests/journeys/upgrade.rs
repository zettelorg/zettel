//! A new version of the server on a database that an older one has left.
//!
//! `scripts/dev/ship-migrations.sh` writes `crates/e2e/shipped/` once a release is out: the checksums of
//! its migrations, which never change again, and the data of a small server with their schema.

mod going_on;
mod since_0_3;
mod since_0_3_1;
mod since_0_3_2;
mod there;
mod tokens;

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ApiTokenList, CreatedPublicLink, InstanceRole, PagePublicLinks,
    PublicLinkAddress, PublicLinkSecret, PublicLinkSettings, PublicPage, PublicReach, ShownAddress,
    TokenActivityPage, TokenReach, TokenScope,
};
use zettel_e2e::{CallError, Person, Settings, shipped, typed};
use zettel_test_support::{TestDb, migrations};

use there::There;

/// A data file of a small server, in the order in which they were made. A later one has what the earlier ones have
/// and more, and none of them ever gets more: whatever is looked for names the first file that has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shipped {
    /// People, workspaces and the tree of pages: the tables that there were when pages had no text yet.
    Tree,
    /// Releases 0.1.0 and 0.1.1: everything that a server of them writes, as `zettel_e2e::shipped` names it.
    V0_1,
    /// Release 0.3.0: threads and an inbox that people are told in, an address of a public link that is kept, a
    /// conversation with the assistant, and people who come by the list of a sign-in provider.
    V0_3,
    /// Release 0.3.1: comments on words, one of which are gone, a page that came with an own export, and an address of
    /// a public link that is stored as it is, because the server had no key.
    V0_3_1,
    /// Release 0.3.2: databases, answers of the assistant, people who are told of a mention in a page, notes from a folder,
    /// what a model makes of every page for search by meaning, and a second secret key.
    V0_3_2,
}

impl Shipped {
    /// Every file. The one of the last migration that has shipped is among them: the first test says so.
    const ALL: [Self; 5] = [
        Self::Tree,
        Self::V0_1,
        Self::V0_3,
        Self::V0_3_1,
        Self::V0_3_2,
    ];

    /// The last migration that its server had.
    const fn last(self) -> i64 {
        match self {
            Self::Tree => 20_261_226_000_400,
            Self::V0_1 => 20_261_228_008_000,
            Self::V0_3 => 20_261_231_121_000,
            Self::V0_3_1 => 20_270_101_004_000,
            Self::V0_3_2 => 20_270_101_020_000,
        }
    }

    const fn data(self) -> &'static str {
        match self {
            Self::Tree => include_str!("../../shipped/20261226000400.sql"),
            Self::V0_1 => include_str!("../../shipped/20261228008000.sql"),
            Self::V0_3 => include_str!("../../shipped/20261231121000.sql"),
            Self::V0_3_1 => include_str!("../../shipped/20270101004000.sql"),
            Self::V0_3_2 => include_str!("../../shipped/20270101020000.sql"),
        }
    }

    /// The titles of the pages that the member of the first workspace sees, sorted.
    fn titles(self) -> Vec<&'static str> {
        let there = TITLES.iter().filter(|(since, _)| *since <= self);
        there.map(|(_, title)| *title).collect()
    }
}

/// The pages that the member of the first workspace sees, sorted by title, each with the first file that has it.
const TITLES: &[(Shipped, &str)] = &[
    (Shipped::V0_3_1, "Boat rules"),
    (Shipped::V0_3_1, "Boat rules for guests"),
    (Shipped::Tree, "Budget"),
    (Shipped::Tree, "Diary"),
    (Shipped::V0_3_2, "Dropping the anchor"),
    (Shipped::V0_3_2, "Garden"),
    (Shipped::V0_3_2, "Imported from Markdown"),
    (Shipped::V0_1, "Imported from Trilium"),
    (Shipped::V0_3_1, "Imported from Zettel"),
    (Shipped::Tree, "Minutes"),
    (Shipped::Tree, "Notes for Gus"),
    (Shipped::V0_1, "Packing list"),
    (Shipped::V0_1, "Pancakes"),
    (Shipped::Tree, "Plan"),
    (Shipped::V0_1, "Recipes"),
    (Shipped::Tree, "Salaries"),
];

/// Tables of a data file that have no rows, each with why no server of that version can have one there. Every other
/// table of that file has rows, and a table that is here has none: the test fails both ways. An entry stays for
/// good, as its file does. When a later server begins to write there, the file of that one gets no entry.
const NEVER_WRITTEN: &[(Shipped, &str, &str)] = &[
    (
        Shipped::V0_1,
        "notifications",
        "the table is there since 0.1.0, and up to 0.1.1 nothing tells anybody of a comment or a mention",
    ),
    (
        Shipped::V0_1,
        "page_mentions",
        "the table is there since 0.1.0, and up to 0.1.1 nothing reads the mentions out of the text of a page",
    ),
    (
        Shipped::V0_3,
        "ai_turns",
        "no route of 0.3.0 asks the assistant anything, so a conversation has no turns",
    ),
    (
        Shipped::V0_3,
        "ai_lookups",
        "no route of 0.3.0 asks the assistant anything, so it looks nothing up",
    ),
    (
        Shipped::V0_3,
        "ai_sources",
        "no route of 0.3.0 asks the assistant anything, so no answer has a source",
    ),
    (
        Shipped::V0_3,
        "ai_usage",
        "no route of 0.3.0 asks the assistant anything, so nothing is used",
    ),
    (
        Shipped::V0_3,
        "databases",
        "the routes for databases are not built in 0.3.0",
    ),
    (
        Shipped::V0_3,
        "database_columns",
        "the routes for databases are not built in 0.3.0",
    ),
    (
        Shipped::V0_3,
        "database_views",
        "the routes for databases are not built in 0.3.0",
    ),
    (
        Shipped::V0_3,
        "page_mentions",
        "up to 0.3.0 nothing reads the mentions out of the text of a page",
    ),
    (
        Shipped::V0_3_1,
        "ai_turns",
        "no route of 0.3.1 asks the assistant anything, so a conversation has no turns",
    ),
    (
        Shipped::V0_3_1,
        "ai_lookups",
        "no route of 0.3.1 asks the assistant anything, so it looks nothing up",
    ),
    (
        Shipped::V0_3_1,
        "ai_sources",
        "no route of 0.3.1 asks the assistant anything, so no answer has a source",
    ),
    (
        Shipped::V0_3_1,
        "ai_usage",
        "no route of 0.3.1 asks the assistant anything, so nothing is used",
    ),
    (
        Shipped::V0_3_1,
        "databases",
        "the routes for databases are not built in 0.3.1",
    ),
    (
        Shipped::V0_3_1,
        "database_columns",
        "the routes for databases are not built in 0.3.1",
    ),
    (
        Shipped::V0_3_1,
        "database_views",
        "the routes for databases are not built in 0.3.1",
    ),
    (
        Shipped::V0_3_1,
        "page_mentions",
        "up to 0.3.1 nothing reads the mentions out of the text of a page",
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
        let kept = Shipped::ALL.iter().any(|kept| kept.last() == *version);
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

/// The people of `World` find what they had: passwords, sessions, tokens and pages, and whatever else that file
/// has.
async fn everything_is_there(
    server: &zettel_e2e::Server,
    db: &TestDb,
    small: Shipped,
) -> Result<()> {
    let (member, me) = there::sign_in(server, "member-a").await?;
    ensure!(me.instance_role == InstanceRole::User, "{me:?}");
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("{me:?}");
    };
    let titles = member.member_of(workspace.id).titles().await?;
    ensure!(titles == small.titles(), "{titles:?}");
    let sessions = "SELECT id::text FROM sessions WHERE expires_at = '2100-01-01'";
    let sessions = db.texts(sessions, &[]).await?;
    ensure!(!sessions.is_empty(), "everybody was signed out");
    let wrong = "SELECT id::text FROM pages_with_wrong_list";
    ensure!(db.texts(wrong, &[]).await?.is_empty(), "wrong access lists");
    let missing = There::new(server, db).await?.missing(small).await;
    ensure!(missing.is_empty(), "not as it was: {missing:#?}");
    Ok(())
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
async fn expect_filled(db: &TestDb, small: Shipped) -> Result<()> {
    let version = small.last();
    let listed = NEVER_WRITTEN.iter().filter(|(of, ..)| *of == small);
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
    for small in Shipped::ALL {
        let version = small.last();
        let db = TestDb::left_at(Some(version)).await?;
        db.load(small.data()).await?;
        expect_filled(&db, small).await?;
        // The key that the small server sealed with: without it nobody can say whether what is sealed still opens.
        let settings =
            || anyhow::Ok(Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY));
        let server = settings()?.start().await?;
        let there = everything_is_there(&server, &db, small).await;
        there.with_context(|| format!("from {version}"))?;
        // It is as good as new: the next start finds nothing to do.
        server.stop().await?;
        let server = settings()?.start().await?;
        everything_is_there(&server, &db, small).await?;
        server.stop().await?;
        db.close().await?;
    }
    Ok(())
}

/// The inbox on a database of a server that told nobody of anything. Nobody is told of what was said before the
/// upgrade, and the first answer after it tells whoever wrote in the thread then.
#[tokio::test]
async fn an_answer_in_a_thread_from_before_the_upgrade_tells_who_wrote_in_it() -> Result<()> {
    let small = Shipped::V0_1;
    let db = TestDb::left_at(Some(small.last())).await?;
    db.load(small.data()).await?;
    let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY);
    let server = settings.start().await?;
    There::new(&server, &db).await?.answered().await?;
    server.stop().await?;
    db.close().await
}

/// An AI client that asked first what a change would do, as one had to. No later server has a word for that.
const ASKED: &str = "INSERT INTO token_activity
                         (workspace_id, id, user_id, token_id, token_name, via, operation, outcome)
                     SELECT workspace_id, uuidv7(), user_id, id, name, 'mcp', 'trash_page', 'asked'
                       FROM api_tokens WHERE scope = 'write'";

/// The box that let AI clients write with a token for the whole workspace.
const TICKED: &str = "UPDATE api_tokens SET mcp_writes_everywhere = TRUE WHERE scope = 'write'";

/// The list goes back 90 days, and one day this data will be older than that.
const OF_TODAY: &str = "UPDATE token_activity SET at = now()";

/// The list of what programs changed can be read, with everything in it that was a change, and the token goes on.
#[tokio::test]
async fn what_ai_clients_asked_an_older_server_is_forgotten_and_what_they_did_is_not() -> Result<()>
{
    let small = Shipped::V0_1;
    let db = TestDb::left_at(Some(small.last())).await?;
    db.load(small.data()).await?;
    for change in [ASKED, TICKED] {
        assert_eq!(db.run(change, &[]).await?, 1, "{change}");
    }
    db.run(OF_TODAY, &[]).await?;
    let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY);
    let server = settings.start().await?;
    let (member, me) = there::sign_in(&server, "member-a").await?;
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("{me:?}");
    };
    let member = member.member_of(workspace.id);
    let list = member.call("list_token_activity", &[]);
    let lines = list.get::<TokenActivityPage>().await?.items;
    let lines: Vec<_> = lines
        .iter()
        .map(|it| (it.operation.as_str(), it.outcome))
        .collect();
    let done = ActivityOutcome::Done;
    assert_eq!(lines, [("write_page", done), ("create_page", done)]);
    let tokens = member
        .call("list_tokens", &[])
        .get::<ApiTokenList>()
        .await?
        .items;
    let writes = tokens.iter().filter(|it| it.scope == TokenScope::Write);
    let reach: Vec<_> = writes.map(|it| it.reach).collect();
    assert_eq!(reach, [TokenReach::EVERYWHERE]);
    server.stop().await?;
    db.close().await
}

/// Chunks of a blob that is gone and on no list. Up to 0.1.1 a server could leave such behind when it was killed
/// while it deleted the bytes of files, and nothing ever looked for them.
const LOST: &str = "INSERT INTO blob_chunks (workspace_id, blob_id, seq, data)
                    SELECT lost.workspace_id, lost.blob_id, seq, 'bytes'
                      FROM (SELECT workspace_id, gen_random_uuid() AS blob_id FROM blobs LIMIT 1) lost,
                           generate_series(0, 2) seq";

/// The next server finds them, deletes them, and keeps every file.
#[tokio::test]
async fn bytes_that_an_older_server_lost_sight_of_are_deleted() -> Result<()> {
    let small = Shipped::V0_1;
    let db = TestDb::left_at(Some(small.last())).await?;
    db.load(small.data()).await?;
    assert_eq!(db.run(LOST, &[]).await?, 3);
    let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY);
    let server = settings.start().await?;
    everything_is_there(&server, &db, small).await?;
    server.stop().await?;
    db.close().await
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

/// One more link for the page that has one, beside it and the same otherwise.
const SECOND_LINK: &str = "
    INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, shows, made_by, kept_by)
    SELECT workspace_id, gen_random_uuid(), page_id, sha256('a second one'), shows, made_by, kept_by
      FROM public_links";

/// A server of 0.1 gave a page one link and kept nothing of its address. That link is listed as shown once, which
/// `there.rs` looks at with everything else. Here its person takes what its row offers: a new address, which is
/// kept from then on, and a second link beside it.
#[tokio::test]
async fn a_link_of_an_older_server_gets_an_address_that_is_kept() -> Result<()> {
    let small = Shipped::V0_1;
    let db = TestDb::left_at(Some(small.last())).await?;
    db.load(small.data()).await?;
    // It is the schema of then: a page has one link, and no second one.
    let refused = db.run(SECOND_LINK, &[]).await.err();
    let refused = refused.context("the page of an older server took two")?;
    let refused = format!("{refused:#}");
    ensure!(refused.contains("public_links_page_key"), "{refused}");

    let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY);
    let server = settings.start().await?;
    let secret = shipped::link();
    let visitor = Person::stranger(server.url())?;
    let seen: PublicPage = visitor.call("open_public_link", &[&secret]).get().await?;
    ensure!(seen.page.title.as_str() == "Plan", "{seen:?}");

    let (owner, me) = there::sign_in(&server, "owner-a").await?;
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("{me:?}");
    };
    let owner = owner.member_of(workspace.id);
    let page = seen.page.page_id;
    let listed: PagePublicLinks = owner.call("list_page_public_links", &[&page]).get().await?;
    let [link] = &listed.items[..] else {
        anyhow::bail!("{listed:?}");
    };
    ensure!(
        link.address == PublicLinkAddress::ShownOnce,
        "an address that nobody kept is said to be kept: {link:?}"
    );
    ensure!(link.settings.name.is_none(), "{link:?}");
    let asked: ShownAddress = owner
        .call("read_public_link_address", &[&page, &link.id])
        .get()
        .await?;
    ensure!(matches!(asked, ShownAddress::ShownOnce), "it was shown");

    // The offer of the menu: a new address, which is kept. The old one opens nothing any more.
    let renew = owner.call("renew_public_link", &[&page, &link.id]);
    let renewed: CreatedPublicLink = renew.get().await?;
    ensure!(
        renewed.link.address == PublicLinkAddress::Kept,
        "{renewed:?}"
    );
    let again: ShownAddress = owner
        .call("read_public_link_address", &[&page, &link.id])
        .get()
        .await?;
    ensure!(
        matches!(&again, ShownAddress::Address { address } if address.expose() == renewed.address.expose()),
        "the new address is not the one that is kept"
    );
    let old = visitor.call("open_public_link", &[&secret]);
    let Err(CallError::Refused(old)) = old.get::<PublicPage>().await else {
        anyhow::bail!("the old address still opens the page");
    };
    ensure!(old.code == ApiErrorCode::LinkInvalid, "{old:?}");
    let (_, fresh) = renewed
        .address
        .expose()
        .split_once("/shared/")
        .context("no link")?;
    let fresh: PublicLinkSecret = fresh.to_owned().try_into()?;
    visitor
        .call("open_public_link", &[&fresh])
        .get::<PublicPage>()
        .await?;

    // And the page takes a second link now.
    let wish = PublicLinkSettings {
        name: Some(typed("Press")?),
        shows: PublicReach::Page,
        ends_at: None,
    };
    let make = owner.call("create_public_link", &[&page]).body(&wish);
    make.get::<CreatedPublicLink>().await?;
    // Both are sealed with the key of the server, and `zettel verify` opens them.
    let verified = server.settings().run(&["verify"]).await?;
    let open = "Addresses of public links, sealed: 2. All of them open.";
    ensure!(
        verified.code == 0 && verified.out.contains(open),
        "{verified:?}"
    );
    server.stop().await?;
    db.close().await
}
