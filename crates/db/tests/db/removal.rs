//! What was deleted, while its rows are still there: nobody finds it, no job does anything with it but remove
//! it, and in the end nothing is left.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use tokio::time::timeout;
use zettel_api::{
    AccessLevel, ApiErrorCode, ApiTokenSecret, Grantee, InviteRole, NewWorkspace, Placement,
    RestorePage, TokenScope, WorkspaceName, WorkspaceSlug,
};
use zettel_db::approval::{Deed, Hidden};
use zettel_db::body::start;
use zettel_db::{Channel, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, Fixture, ImportWorld, PageWorld, TagWorld, Tree};

use crate::approver::Always;
use crate::support::{handle, principal, refusal, refused_as, scope, session, world};
use crate::tenancy::{tenant_rows, until_waiting};

/// Tables that keep rows of a deleted workspace until those are removed. **Nothing reads one of them for
/// somebody who is no member, and no job does.** Whoever adds a table decides that, and says it here.
const UNTIL_REMOVED: [&str; 23] = [
    "access_grants",
    "access_lists",
    "audit_log",
    // Only by the id of a file that somebody was let at.
    "blob_chunks",
    "blobs",
    "files",
    "groups",
    // `Db::claim_import` has to leave out deleted workspaces once it is there.
    "import_items",
    "imports",
    // `Db::clean_log` removes old rows of these, whosever they are.
    "page_doc",
    "page_doc_client",
    "page_doc_damaged",
    "page_doc_unseen",
    "page_doc_update",
    "page_link",
    "page_projection",
    "page_revision",
    "pages",
    "properties",
    "property_options",
    "property_values",
    "spaces",
    "workspace_storage",
];

async fn furnish(test_db: &TestDb, workspace: &Fixture) -> Result<PageWorld> {
    let pages = PageWorld::create(test_db, workspace).await?;
    BodyWorld::create(test_db, workspace, &pages).await?;
    TagWorld::create(test_db, workspace, &pages).await?;
    ImportWorld::create(test_db, workspace, &pages).await?;
    Ok(pages)
}

/// The tables that have rows of this workspace.
async fn filled(test_db: &TestDb, workspace: &Fixture) -> Result<BTreeSet<String>> {
    let rows = tenant_rows(test_db, workspace.id).await?;
    let filled = rows.into_iter().filter(|(_, rows)| !rows.is_empty());
    Ok(filled.map(|(table, _)| table).collect())
}

async fn count(test_db: &TestDb, sql: &'static str) -> Result<usize> {
    let found = test_db.texts(sql, &[]).await?;
    let found = found.into_iter().flatten().next().context("no number")?;
    Ok(found.parse()?)
}

/// The pages of [`Tree::many`].
async fn left(test_db: &TestDb) -> Result<usize> {
    count(
        test_db,
        "SELECT count(*)::text FROM pages WHERE title LIKE 'Page %'",
    )
    .await
}

/// Removes some of what was deleted, and ends in the middle. A look at it later goes on.
async fn remove_a_part(test_db: &TestDb, tree: &Tree<'_>) -> Result<()> {
    let before = left(test_db).await?;
    tree.stop_removing().await?;
    // By a server of its own, which would leave it alone for a while now.
    let removed = handle(test_db).remove_deleted().await?;
    ensure!(removed.again.is_some(), "it was not stopped");
    tree.go_on_removing().await?;
    let now = left(test_db).await?;
    ensure!(0 < now && now < before, "{now} of {before} are left");
    Ok(())
}

fn slug(slug: &str) -> Result<WorkspaceSlug> {
    Ok(WorkspaceSlug::try_from(slug.to_owned())?)
}

/// Goes over everything that has a workspace: in the moment when it is deleted, and with half of it removed.
#[tokio::test]
async fn a_deleted_workspace_is_there_for_nobody() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = furnish(&test_db, &world.a).await?;
    furnish(&test_db, &world.b).await?;
    let tree = Tree::new(&test_db, &world.a);
    tree.many(pages.root, 900).await?;
    let started = start(&test_db.url()).await?;
    // Of the import that is over, in both.
    db.clean_up_dropped().await;
    let others = tenant_rows(&test_db, world.b.id).await?;
    let everything = filled(&test_db, &world.a).await?;
    let a = &world.a;
    let actors = [&a.owner, &a.admin, &a.member, &a.guest];
    let secret = a.api_token(&test_db, &a.member, TokenScope::Write).await?;
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
    ensure!(
        db.principal_by_token(&secret, Channel::Rest)
            .await?
            .is_some()
    );
    // Everything there is a job for.
    for sql in [
        "UPDATE page_projection SET projector_version = 0",
        "UPDATE invites SET expires_at = now() + interval '1 day', accepted_at = NULL, accepted_by = NULL",
    ] {
        test_db.run(sql, &[]).await?;
    }
    let held = scope(&db, &a.owner, a.id).await?;
    let member = scope(&db, &a.member, a.id).await?;
    db.delete_workspace(&held, &slug("a")?).await?;

    let look = async |when: &str| -> Result<()> {
        let still = filled(&test_db, a).await?;
        let kept = BTreeSet::from(UNTIL_REMOVED.map(str::to_owned));
        let found: Vec<_> = still.difference(&kept).collect();
        ensure!(found.is_empty(), "{when}, {found:?} still have rows");
        for actor in actors {
            let caller = principal(&db, actor).await?;
            let entered = db.enter(&caller, a.id).await;
            assert_eq!(refused_as(entered), Some(ApiErrorCode::NotFound), "{when}");
            let me = session(&db, actor).await?.context("signed in")?;
            let me = db.me(&me).await?;
            ensure!(
                me.workspaces.iter().all(|it| it.id != a.id),
                "{when}: {me:?}"
            );
        }
        // Whoever was let in a moment before.
        assert_eq!(
            refused_as(db.workspace(&held).await),
            Some(ApiErrorCode::NotFound)
        );
        let again = db.delete_workspace(&held, &slug("a")?).await;
        assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
        let page = db.page_access(&member, pages.root, AccessLevel::View);
        assert_eq!(refused_as(page.await), Some(ApiErrorCode::NotFound));
        ensure!(
            db.tree_page(&member, None).await?.pages.is_empty(),
            "{when}"
        );
        ensure!(
            db.principal_by_token(&secret, Channel::Rest)
                .await?
                .is_none()
        );
        // Whoever is not in it yet.
        let joined = [(slug("a")?, InviteRole::Member)];
        let unknown = db.join_by_group(world.outsider.id, &joined).await?;
        assert_eq!(unknown, [slug("a")?], "{when}");
        // The jobs.
        let behind = started.db.bodies_behind(None, 1000).await?;
        ensure!(
            !behind.is_empty(),
            "there is nothing to do in the other one"
        );
        for behind in behind {
            ensure!(
                behind.body.workspace_id() == world.b.id,
                "{when}: {behind:?}"
            );
        }
        started.db.clean_log(&started.writer).await?;
        Ok(())
    };
    look("at once").await?;
    remove_a_part(&test_db, &tree).await?;
    look("with a part removed").await?;

    // Its address is free, also while its rows are there.
    let root = session(&db, &world.instance_admin)
        .await?
        .context("signed in")?;
    let new = NewWorkspace {
        name: WorkspaceName::try_from("Another".to_owned())?,
        slug: slug("a")?,
    };
    let admin = root.instance_admin().context("an admin")?;
    let another = db.create_workspace(&admin, &new).await?;

    // Another server goes on with it.
    assert_eq!(handle(&test_db).clean_up().await, None);
    assert_eq!(filled(&test_db, a).await?, BTreeSet::new());
    let kept = count(&test_db, "SELECT count(*)::text FROM workspaces").await?;
    assert_eq!(kept, 2);
    ensure!(everything.len() > 25, "{everything:?}");
    let undone = "UPDATE page_projection SET projector_version = 1";
    test_db.run(undone, &[]).await?;
    let now = tenant_rows(&test_db, world.b.id).await?;
    for (before, now) in others.iter().zip(&now) {
        if before.0 != "invites" {
            assert_eq!(before, now);
        }
    }
    let there = scope(&db, &world.instance_admin, another.id).await?;
    assert_eq!(db.workspace(&there).await?.name.as_str(), "Another");
    started.db.close().await;
    test_db.close().await
}

/// A page in the trash with so many below it that they cannot all go at once. One belongs to somebody else, and
/// one was put in the trash by itself before.
#[tokio::test]
async fn deleted_pages_are_there_for_nobody() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = furnish(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let a = &world.a;
    tree.many(pages.child, 1100).await?;
    tree.invite(pages.child, AccessLevel::View, &a.owner)
        .await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let admin = scope(&db, &a.admin, a.id).await?;
    let spaces = db.orphans(&admin).await?;
    let invites = "SELECT count(*)::text FROM invites WHERE page_id IS NOT NULL";
    let others = count(&test_db, invites).await?;
    let new = serde_json::from_value(serde_json::json!({ "name": "Only below" }))?;
    let tag = db.create_tag(&owner, &new).await?.id;
    db.tag_page(&owner, pages.child, tag).await?;
    db.trash_page(&owner, pages.root).await?;
    let started = start(&test_db.url()).await?;
    let projections = "UPDATE page_projection SET projector_version = 0";
    test_db.run(projections, &[]).await?;

    // Only a part of what is in the trash.
    db.delete_page(&owner, pages.child).await?;
    assert_eq!(count(&test_db, invites).await?, others - 1);
    let look = async |when: &str| -> Result<()> {
        for reader in [&owner, &admin, &member] {
            let page = db.page_access(reader, pages.child, AccessLevel::View);
            assert_eq!(
                refused_as(page.await),
                Some(ApiErrorCode::NotFound),
                "{when}"
            );
            for page in db.trash(reader, None).await?.pages {
                ensure!(
                    !page.title.as_str().starts_with("Page "),
                    "{when}: {page:?}"
                );
            }
        }
        assert_eq!(db.orphans(&admin).await?, spaces, "{when}");
        // Whoever has to agree that a program deletes the tag is not told of a page that they cannot see.
        let approver = Always::new(false);
        let asking = owner.clone().asking(approver.clone());
        let refused = db.delete_tag(&asking, tag).await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict), "{when}");
        let [Deed::DeleteTag { pages: on, .. }] = &approver.asked()[..] else {
            anyhow::bail!("{when}: {approver:?}");
        };
        assert_eq!((on.seen, on.hidden), (0, Hidden::Nothing), "{when}");
        for behind in started.db.bodies_behind(None, 1000).await? {
            ensure!(behind.body.page_id() != pages.child, "{when}");
        }
        let back = db.restore_page(&owner, pages.child, &RestorePage::Original);
        assert_eq!(
            refused_as(back.await),
            Some(ApiErrorCode::NotFound),
            "{when}"
        );
        let again = db.delete_page(&owner, pages.child).await;
        assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound), "{when}");
        // The page of somebody else is theirs still.
        let kept = db.page_access(&member, pages.restricted, AccessLevel::Full);
        assert_eq!(kept.await?.placement(), Placement::Root, "{when}");
        Ok(())
    };
    look("at once").await?;
    remove_a_part(&test_db, &tree).await?;
    look("with a part removed").await?;

    // Theirs alone are left in a space.
    let empty = tree.team_space("Empty").await?;
    tree.grant(empty.list, Grantee::Everyone, AccessLevel::Full)
        .await?;
    let many = tree.page(empty.top(), "Many").await?;
    tree.many(many, 1100).await?;
    db.trash_page(&owner, many).await?;
    let full = refusal(db.delete_space(&owner, empty.id).await)?;
    db.delete_page(&owner, many).await?;
    let soon = refusal(db.delete_space(&owner, empty.id).await)?;
    assert_eq!(
        (full.code, soon.code),
        (ApiErrorCode::Conflict, ApiErrorCode::Conflict)
    );
    ensure!(
        soon.message != full.message && soon.message.contains("try again"),
        "{soon:?}"
    );

    // The page that they were in has nothing below it that anybody would have to be told of.
    let approver = Always::new(false);
    let asking = owner.clone().asking(approver.clone());
    let refused = db.delete_page(&asking, pages.root).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    let [Deed::DeletePage { keeps_some, .. }] = &approver.asked()[..] else {
        anyhow::bail!("{approver:?}");
    };
    assert!(!keeps_some, "{approver:?}");

    // What they were in goes for good, or comes back, as if they were gone.
    db.restore_page(&owner, pages.root, &RestorePage::Original)
        .await?;
    db.trash_page(&owner, pages.root).await?;
    db.delete_page(&owner, pages.root).await?;
    assert_eq!(db.clean_up_dropped().await, None);
    assert_eq!(left(&test_db).await?, 0);
    look("in the end").await?;
    db.delete_space(&owner, empty.id).await?;
    let marks = "SELECT count(*)::text FROM access_lists WHERE deleted_at IS NOT NULL";
    assert_eq!(count(&test_db, marks).await?, 0);
    let wrong = "SELECT count(*)::text FROM pages_with_wrong_list";
    assert_eq!(count(&test_db, wrong).await?, 0);
    started.db.close().await;
    test_db.close().await
}

/// Each page has one below it, so they can only go one after the other.
#[tokio::test]
async fn a_deep_tree_goes_from_its_lowest_page_up() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    Tree::new(&test_db, &world.a).many(pages.root, 60).await?;
    // The ids say the opposite of what is below what.
    let deep = "WITH chain AS (
                  SELECT id, lead(id) OVER (ORDER BY id) AS above FROM pages WHERE title LIKE 'Page %')
                UPDATE pages p SET parent_id = coalesce(chain.above, p.parent_id) FROM chain
                 WHERE p.id = chain.id";
    test_db.run(deep, &[]).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.delete_workspace(&owner, &slug("a")?).await?;
    assert_eq!(db.remove_deleted().await?.count, 1);
    assert_eq!(filled(&test_db, &world.a).await?, BTreeSet::new());
    test_db.close().await
}

/// One page can have more than all others together, so it does not go in one step either.
#[tokio::test]
async fn a_page_with_very_many_entries_goes_in_parts() -> Result<()> {
    let (test_db, world, db) = world().await?;
    furnish(&test_db, &world.a).await?;
    // Of one that has none below it, whose turn comes first.
    let entries =
        "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, writer)
                   SELECT workspace_id, page_id, generation, n, '\\x00', uuidv7()
                     FROM generate_series(1001, 6000) n, (
                            SELECT * FROM page_doc d WHERE NOT EXISTS (
                              SELECT 1 FROM pages c WHERE c.parent_id = d.page_id) LIMIT 1) AS doc";
    assert_eq!(test_db.run(entries, &[]).await?, 5000);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.delete_workspace(&owner, &slug("a")?).await?;
    // No page can go, so what is gone nevertheless went in steps of its own.
    let tree = Tree::new(&test_db, &world.a);
    tree.stop_removing().await?;
    ensure!(
        db.remove_deleted().await?.again.is_some(),
        "it was not stopped"
    );
    let left = "SELECT count(*)::text FROM page_doc_update WHERE seq > 1000";
    let left = count(&test_db, left).await?;
    ensure!(0 < left && left <= 2000, "{left} are left");
    tree.go_on_removing().await?;
    assert_eq!(handle(&test_db).clean_up_dropped().await, None);
    assert_eq!(filled(&test_db, &world.a).await?, BTreeSet::new());
    test_db.close().await
}

/// Somebody signs in whom a group at the provider lets in, and waits for the workspace while it is deleted.
#[tokio::test]
async fn nobody_joins_a_workspace_that_was_deleted_meanwhile() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut deleting = test_db.pool().begin().await?;
    for sql in [
        "UPDATE workspaces SET deleted_at = now() WHERE id = $1",
        "DELETE FROM memberships WHERE workspace_id = $1",
    ] {
        sqlx::query(sql)
            .bind(world.a.id.0)
            .execute(&mut *deleting)
            .await?;
    }
    let joined = [(slug("a")?, InviteRole::Member)];
    let deleting = async {
        until_waiting(&test_db, 1).await?;
        anyhow::Ok(deleting.commit().await?)
    };
    let (joined, deleted) = tokio::join!(db.join_by_group(world.outsider.id, &joined), deleting);
    deleted?;
    joined?;
    assert!(!filled(&test_db, &world.a).await?.contains("memberships"));
    test_db.close().await
}

/// Runs statements that a test needs, each for itself.
async fn run_all(test_db: &TestDb, statements: &[&'static str]) -> Result<()> {
    for sql in statements {
        sqlx::raw_sql(*sql).execute(test_db.pool()).await?;
    }
    Ok(())
}

/// Nobody has to wait for the next hour: whoever deletes something tells the job.
#[tokio::test]
async fn whoever_deletes_something_wakes_the_job() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    Tree::new(&test_db, &world.a).many(pages.root, 1100).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let is_told = async || {
        timeout(Duration::from_millis(200), db.dropped())
            .await
            .is_ok()
    };
    db.trash_page(&owner, pages.root).await?;
    ensure!(!is_told().await, "nothing was deleted yet");
    db.delete_page(&owner, pages.root).await?;
    ensure!(is_told().await, "a page was deleted");
    ensure!(!is_told().await, "it was told once already");
    db.delete_workspace(&owner, &slug("a")?).await?;
    ensure!(is_told().await, "a workspace was deleted");
    // Those that were deleted before are still there, and were no pages of it any more.
    ensure!(left(&test_db).await? == 1100, "they were removed already");
    let kept = "SELECT count(*)::text FROM pages p JOIN access_lists l ON l.id = p.access_list_id
                 WHERE l.deleted_at IS NULL";
    let kept = count(&test_db, kept).await?;
    let line = "SELECT detail FROM instance_audit_log WHERE action = 'workspace_deleted'";
    let line = test_db
        .texts(line, &[])
        .await?
        .remove(0)
        .context("no line")?;
    ensure!(line.contains(&format!("({kept} page")), "{kept}: {line}");
    test_db.close().await
}

/// All of these pages could go at once, as none is below another one. Each step waits as long as it took, so that
/// the disk is there for others.
#[tokio::test]
async fn a_step_is_small_and_followed_by_a_pause() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    tree.many(pages.root, 900).await?;
    run_all(
        &test_db,
        &[
            "UPDATE pages p SET parent_id = r.id FROM pages r WHERE r.title = 'Plan' AND p.title LIKE 'Page %'
                AND r.workspace_id = p.workspace_id",
            "CREATE TABLE steps (pages BIGINT, at TIMESTAMPTZ)",
            "CREATE FUNCTION note_step() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 PERFORM pg_sleep(0.1);
                 INSERT INTO steps SELECT count(*), clock_timestamp() FROM gone;
                 RETURN NULL;
             END $$",
            "CREATE TRIGGER note_step AFTER DELETE ON pages REFERENCING OLD TABLE AS gone
                 FOR EACH STATEMENT EXECUTE FUNCTION note_step()",
        ],
    )
    .await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.delete_workspace(&owner, &slug("a")?).await?;
    assert_eq!(db.remove_deleted().await?.again, None);
    let most = "SELECT max(pages)::text FROM steps";
    ensure!(count(&test_db, most).await? <= 200, "too many at once");
    // The 0.1 s of the step before, and as long again.
    let quick =
        "SELECT count(*)::text FROM (SELECT at - lag(at) OVER (ORDER BY at) AS gap FROM steps
                                              WHERE pages > 0) s WHERE gap < interval '0.2 s'";
    assert_eq!(count(&test_db, quick).await?, 0);
    let steps = "SELECT count(*)::text FROM steps WHERE pages > 0";
    ensure!(count(&test_db, steps).await? > 4, "there was only one step");
    test_db.close().await
}

/// One that cannot be removed keeps no other from it, and is left alone for a while. Nothing else is left out:
/// not even when it is the first, the pages of a workspace that is still there, or deleted after it.
#[tokio::test]
async fn one_that_cannot_be_removed_stops_no_other() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let there = PageWorld::create(&test_db, &world.a).await?;
    furnish(&test_db, &world.b).await?;
    let tree = Tree::new(&test_db, &world.a);
    tree.many(there.root, 1100).await?;
    run_all(
        &test_db,
        &[
            "CREATE TABLE tries (at TIMESTAMPTZ)",
            "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF OLD.slug = 'b' THEN RAISE 'the test does not let it go'; END IF;
                 RETURN OLD;
             END $$",
            "CREATE TRIGGER refuse BEFORE DELETE ON workspaces FOR EACH ROW EXECUTE FUNCTION refuse()",
        ],
    )
    .await?;
    let first = scope(&db, &world.b.owner, world.b.id).await?;
    db.delete_workspace(&first, &slug("b")?).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.trash_page(&owner, there.root).await?;
    db.delete_page(&owner, there.root).await?;

    let removed = db.remove_deleted().await?;
    assert_eq!(removed.count, 1, "the pages");
    let again = removed.again.context("nobody is told that one is left")?;
    ensure!(
        Duration::from_secs(50) < again && again <= Duration::from_secs(60),
        "{again:?}"
    );
    assert_eq!(left(&test_db).await?, 0);

    db.delete_workspace(&owner, &slug("a")?).await?;
    let removed = db.remove_deleted().await?;
    assert_eq!(removed.count, 1, "the workspace that was deleted after it");
    ensure!(
        removed.again.is_some_and(|then| then <= again),
        "the pause began anew: {removed:?}"
    );
    assert_eq!(filled(&test_db, &world.a).await?, BTreeSet::new());

    // As after a restart, or after the pause.
    run_all(&test_db, &["DROP TRIGGER refuse ON workspaces"]).await?;
    let db = handle(&test_db);
    let removed = db.remove_deleted().await?;
    assert_eq!((removed.count, removed.again), (1, None));
    let marked = "SELECT count(*)::text FROM workspaces WHERE deleted_at IS NOT NULL";
    assert_eq!(count(&test_db, marked).await?, 0);
    test_db.close().await
}

/// Postgres gives up a statement that deletes more than so much, as one with large pages on a slow disk that takes
/// longer than it may. In the end each page goes by itself, and what is on it one after the other.
#[tokio::test]
async fn what_takes_too_long_goes_in_smaller_parts() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    tree.many_with_text(pages.root, 40).await?;
    run_all(
        &test_db,
        &[
            "CREATE FUNCTION too_slow() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF (SELECT count(*) FROM gone) > 1 THEN
                     RAISE 'canceling statement due to statement timeout' USING ERRCODE = '57014';
                 END IF;
                 RETURN NULL;
             END $$",
            "CREATE FUNCTION still_large() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF EXISTS (SELECT 1 FROM page_doc d WHERE d.page_id = OLD.id)
                    OR EXISTS (SELECT 1 FROM page_projection p WHERE p.page_id = OLD.id) THEN
                     RAISE 'canceling statement due to statement timeout' USING ERRCODE = '57014';
                 END IF;
                 RETURN OLD;
             END $$",
            "CREATE TRIGGER still_large BEFORE DELETE ON pages FOR EACH ROW EXECUTE FUNCTION still_large()",
            "DO $$
             DECLARE large TEXT;
             BEGIN
                 FOREACH large IN ARRAY ARRAY['pages', 'page_doc', 'page_doc_update', 'page_revision',
                                              'page_projection', 'page_doc_client'] LOOP
                     EXECUTE format('CREATE TRIGGER too_slow AFTER DELETE ON %I REFERENCING OLD TABLE AS gone
                                       FOR EACH STATEMENT EXECUTE FUNCTION too_slow()', large);
                 END LOOP;
             END $$",
        ],
    )
    .await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.delete_workspace(&owner, &slug("a")?).await?;
    let removed = db.remove_deleted().await?;
    assert_eq!((removed.count, removed.again), (1, None));
    assert_eq!(filled(&test_db, &world.a).await?, BTreeSet::new());
    test_db.close().await
}
