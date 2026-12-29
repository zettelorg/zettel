//! A workspace, or a page, with so much in it that it cannot all be removed while somebody waits.

use std::cell::Cell;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use zettel_api::{ApiErrorCode, NewWorkspace, SessionState, TokenScope, WorkspaceSummary};
use zettel_e2e::{Person, Stage, refused, typed, until};
use zettel_test_support::fixtures::{PageWorld, Tree};
use zettel_test_support::page_client::{Address, Gone};
use zettel_test_support::socket::Heard;
use zettel_test_support::{AS_LONG_AS_IT_TAKES, Browser, PageClient, Seen, until_within};

use crate::typing::measure::show;
use crate::typing::typist::{Typist, expect_once, read};

const PAGES: &str = "SELECT count(*)::text FROM pages WHERE title LIKE 'Page %'";
const WORKSPACES: &str = "SELECT count(*)::text FROM workspaces WHERE deleted_at IS NOT NULL";
const TEXT: &str = "SELECT count(*)::text FROM page_projection WHERE search_text LIKE 'text %'";

async fn count(stage: &Stage, sql: &'static str) -> Result<u32> {
    let found = stage.db.texts(sql, &[]).await?;
    let found = found.into_iter().flatten().next().context("no number")?;
    Ok(found.parse()?)
}

/// A page of the other workspace.
async fn next_door(stage: &Stage) -> Result<Address> {
    let b = &stage.world.b;
    Ok(Address {
        server: stage.server.settings().address(),
        workspace: b.id,
        page: PageWorld::create(&stage.db, b).await?.root,
    })
}

/// The server is killed again and again while it removes the workspace. Nobody finds it any more meanwhile,
/// and whoever types in another one loses nothing.
#[tokio::test]
async fn a_large_workspace_is_gone_at_once_and_removed_also_by_the_next_server() -> Result<()> {
    let mut stage = Stage::new().await?;
    let a = stage.world.a.clone();
    let (root, before) = (stage.pages.root, 6_000);
    let tree = Tree::new(&stage.db, &a);
    tree.many_with_text(root, before).await?;
    let elsewhere = next_door(&stage).await?;
    let mut bea = Typist::new(&stage.world.b.member, elsewhere, 1)?;
    let mut typing = bea.come().await?;
    bea.type_one(&mut typing).await?;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Read).await?;
    let here = Address {
        workspace: a.id,
        page: root,
        ..elsewhere
    };
    let mut reading = PageClient::open(here, &a.member, Browser::new(2)?).await?;
    let member = stage.member(&a.member)?;
    let mut listening = member.listen().await?;

    let owner = stage.member(&a.owner)?;
    let asked = Instant::now();
    let delete = owner.call("delete_workspace", &[]);
    delete.query("confirm", &a.slug).done().await?;
    let took = asked.elapsed();
    ensure!(took < Duration::from_secs(2), "it took {took:?}");
    ensure!(count(&stage, PAGES).await? > 0, "there was nothing left");
    assert_eq!(listening.next().await?, Heard::Closed(4404));
    let gone = reading.end().await?;
    ensure!(gone == Gone::Closed(4404), "{gone:?}");

    let mut last = u32::MAX;
    for _ in 0..3 {
        let now = count(&stage, PAGES).await?;
        until("some of it is removed", async || {
            Ok(count(&stage, PAGES).await? < now.min(last))
        })
        .await?;
        bea.type_one(&mut typing).await?;
        stage.server.kill().await?;
        typing.end().await?;
        bea.leave(typing);
        last = count(&stage, PAGES).await?;
        ensure!(last > 0, "it was removed before the server was killed");
        let settings = stage.server.settings().clone();
        // Half of it is there, which is no damage.
        let looked = settings.run(&["verify"]).await?;
        ensure!(looked.code == 0, "{looked:?}");
        stage.server = settings.start().await?;
        typing = bea.come().await?;

        let url = stage.server.url();
        for actor in [&a.owner, &a.member, &a.guest] {
            let person = Person::signed_in(&url, actor)?;
            let state = person.call("get_session", &[]).get().await?;
            let SessionState::Authenticated { me } = state else {
                bail!("{state:?}");
            };
            ensure!(me.workspaces.iter().all(|it| it.id != a.id), "{me:?}");
            let tree = person.member_of(a.id).tree().await;
            assert_eq!(refused(tree)?, ApiErrorCode::NotFound);
        }
        let program = Person::program(&url, &secret)?.member_of(a.id);
        let tree = program.tree().await;
        assert_eq!(refused(tree)?, ApiErrorCode::Unauthenticated);
    }
    // Its address is free, although it is still there.
    let admin = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let new = NewWorkspace {
        name: typed("Another")?,
        slug: typed(&a.slug)?,
    };
    let new = admin.call("create_workspace", &[]).body(&new);
    let new: WorkspaceSummary = new.get().await?;
    until("all of it is removed", async || {
        Ok(count(&stage, WORKSPACES).await? == 0)
    })
    .await?;
    assert_eq!(
        (count(&stage, PAGES).await?, count(&stage, TEXT).await?),
        (0, 0)
    );
    let another = admin.member_of(new.id);
    ensure!(another.titles().await?.is_empty(), "it has pages");

    typing.saved().await?;
    bea.leave(typing);
    let lines = read(elsewhere, &stage.world.b.owner).await?;
    expect_once(&lines, bea.typed())?;
    stage.end().await
}

/// How long each of somebody's edits takes to be saved, until `is_over`.
async fn saves(tab: &mut PageClient, is_over: &Cell<bool>) -> Result<Vec<Duration>> {
    let mut took = Vec::new();
    while !is_over.get() {
        tab.listen(Duration::from_millis(100)).await?;
        tab.browser.type_into_first("a")?;
        let sent = Instant::now();
        tab.send_all().await?;
        tab.saved().await?;
        took.push(sent.elapsed());
    }
    Ok(took)
}

/// Deletes the workspace, or its page with everything below, and waits until all of it is removed. Returns when
/// that was answered, and when it was done.
async fn delete(stage: &Stage, is_workspace: bool) -> Result<(Duration, Duration)> {
    let a = &stage.world.a;
    let owner = stage.member(&a.owner)?;
    let asked = Instant::now();
    if is_workspace {
        let delete = owner.call("delete_workspace", &[]);
        delete.query("confirm", &a.slug).done().await?;
    } else {
        owner
            .call("delete_page", &[&stage.pages.root])
            .done()
            .await?;
    }
    let answered = asked.elapsed();
    // Seldom, so that looking does not slow down the saves that are measured meanwhile.
    let seldom = Duration::from_millis(500);
    until_within(
        "nothing of it is left",
        AS_LONG_AS_IT_TAKES,
        seldom,
        async || {
            let left = count(stage, PAGES).await? + count(stage, WORKSPACES).await?;
            Ok(if left == 0 {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{left} rows"))
            })
        },
    )
    .await?;
    Ok((answered, asked.elapsed()))
}

/// How long it takes, and what somebody notices of it who types in another workspace. Run by hand, with a
/// Postgres in `ZETTEL_TEST_DATABASE_URL` that waits for its disk:
///
/// ```text
/// ZETTEL_DELETED_PAGES=100000 cargo nextest run --release -p zettel-e2e --run-ignored only --no-capture deleting
/// ```
#[tokio::test]
#[ignore = "prints timings"]
async fn how_long_deleting_takes() -> Result<()> {
    let pages = std::env::var("ZETTEL_DELETED_PAGES").map_or(Ok(20_000), |pages| pages.parse())?;
    for (what, is_workspace) in [("a workspace", true), ("a page in the trash", false)] {
        let stage = Stage::new().await?;
        let tree = Tree::new(&stage.db, &stage.world.a);
        tree.many_with_text(stage.pages.root, pages).await?;
        println!("{what} with {pages} pages below");
        if !is_workspace {
            tree.trash(stage.pages.root).await?;
        }
        let address = next_door(&stage).await?;
        let mut bea = PageClient::open(address, &stage.world.b.member, Browser::new(1)?).await?;
        bea.write("Somebody types").await?;
        bea.saved().await?;
        let is_over = Cell::new(false);
        let a_while = async {
            tokio::time::sleep(Duration::from_secs(15)).await;
            is_over.set(true);
        };
        let (before, ()) = tokio::join!(saves(&mut bea, &is_over), a_while);
        show("a save before", before?)?;
        is_over.set(false);
        let deleting = async {
            let deleted = delete(&stage, is_workspace).await;
            is_over.set(true);
            deleted
        };
        let (during, deleted) = tokio::join!(saves(&mut bea, &is_over), deleting);
        let (answered, removed) = deleted?;
        println!("  answered after {answered:.1?}, removed after {removed:.1?}");
        show("a save meanwhile", during?)?;
        stage.end().await?;
    }
    Ok(())
}
