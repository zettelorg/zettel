//! What was deleted, while its rows are still there.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::Value;
use uuid::Uuid;
use zettel_db::Db;
use zettel_test_support::fixtures::{ImportWorld, PageWorld, Tree};

use super::people::{Readers, Stage};
use super::reads::{Tally, everything_about};
use super::truth::Truth;

/// Both workspaces with all kinds of things, and `pages` more pages below one of the first.
async fn stage(pages: i32) -> Result<(Stage, PageWorld)> {
    let mut stage = Stage::new().await?;
    let world = super::furnish(&stage.db, &stage.world.a).await?;
    let elsewhere = super::furnish(&stage.db, &stage.world.b).await?;
    ImportWorld::create(&stage.db, &stage.world.a, &world).await?;
    ImportWorld::create(&stage.db, &stage.world.b, &elsewhere).await?;
    stage.add_programs(world.closed.id).await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    tree.many(world.root, pages).await?;
    super::mark(&stage).await?;
    Ok((stage, world))
}

/// The owner of the first workspace asks for this.
async fn owner_asks(stage: &Stage, method: Method, rest: &str) -> Result<()> {
    let owner = stage.callers.first().context("nobody")?;
    let uri = format!("/api/workspaces/{}{rest}", stage.world.a.id.0);
    let answer = owner.send(&stage.app, method, &uri, &Value::Null).await?;
    ensure!(answer.status.is_success(), "{answer:?}");
    Ok(())
}

/// Which workspace is in the path when somebody asks about what is left of the first one.
#[derive(Debug, Clone, Copy)]
enum At {
    /// Its own.
    Own,
    /// The other one, whose people get in.
    Another,
}

/// What there is of one workspace to ask about.
fn things_of(truth: &Truth, workspace: Uuid) -> Truth {
    let mut some = truth.clone();
    some.pages.retain(|it| it.workspace == workspace);
    some.spaces.retain(|it| it.workspace == workspace);
    some.tags.retain(|it| it.workspace == workspace);
    some.imports.retain(|it| it.workspace == workspace);
    some.talks.retain(|it| it.workspace == workspace);
    let pages: BTreeSet<Uuid> = some.pages.iter().map(|it| it.id).collect();
    some.files.retain(|it| pages.contains(&it.page));
    some.versions.retain(|it| pages.contains(&it.page));
    some.databases.keep(|page| pages.contains(&page));
    some
}

/// Removes most of it, and has these read every route about all that is left.
async fn nobody_is_told_of_the_rest((stage, readers): (&Stage, Readers), at: At) -> Result<Truth> {
    let db = Db::from_pool(stage.db.pool().clone());
    let tree = Tree::new(&stage.db, &stage.world.a);
    tree.stop_removing().await?;
    ensure!(
        db.remove_deleted().await?.again.is_some(),
        "it was not stopped"
    );
    let truth = Truth::read(&stage.db).await?;
    // Of the other workspace nothing was deleted, and what is told of that one is looked at elsewhere (`leaks.rs`).
    let left = things_of(&truth, stage.world.a.id.0);
    let workspace = match at {
        At::Own => stage.world.a.id.0,
        At::Another => stage.world.b.id.0,
    };
    let asked = (stage, readers);
    everything_about(&left, asked, workspace, &truth, &mut Tally::default()).await?;
    Ok(truth)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_learns_what_is_left_of_a_deleted_workspace() -> Result<()> {
    of_a_deleted_workspace(Readers::People, At::Own).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nor_does_anybody_who_asks_in_another_workspace() -> Result<()> {
    of_a_deleted_workspace(Readers::People, At::Another).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_program_learns_what_is_left_of_a_deleted_workspace() -> Result<()> {
    of_a_deleted_workspace(Readers::Programs, At::Own).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nor_does_a_program_that_asks_in_another_workspace() -> Result<()> {
    of_a_deleted_workspace(Readers::Programs, At::Another).await
}

async fn of_a_deleted_workspace(readers: Readers, at: At) -> Result<()> {
    let (stage, _) = stage(300).await?;
    let a = stage.world.a.id.0;
    owner_asks(&stage, Method::DELETE, "?confirm=a").await?;
    // Whoever runs the server is told who has deleted what, on purpose.
    let line = "DELETE FROM instance_audit_log WHERE action = 'workspace_deleted'";
    ensure!(
        stage.db.run(line, &[]).await? == 1,
        "it was not written down"
    );
    let truth = nobody_is_told_of_the_rest((&stage, readers), at).await?;
    let left = truth.pages.iter().filter(|page| page.workspace == a);
    ensure!(left.count() > 0, "nothing was left to find");
    for caller in &stage.callers {
        ensure!(truth.role(a, caller.user).is_none(), "{}", caller.name);
        let uri = format!("/api/workspaces/{a}/tree");
        let tree = caller.get(&stage.app, &uri).await?;
        ensure!(tree.status.is_client_error(), "{}: {tree:?}", caller.name);
    }
    stage.db.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_learns_what_is_left_of_deleted_pages() -> Result<()> {
    of_deleted_pages(Readers::People).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_program_learns_what_is_left_of_deleted_pages() -> Result<()> {
    of_deleted_pages(Readers::Programs).await
}

async fn of_deleted_pages(readers: Readers) -> Result<()> {
    let (stage, world) = stage(1_100).await?;
    let page = format!("/pages/{}", world.root.0);
    owner_asks(&stage, Method::POST, &format!("{page}/trash")).await?;
    owner_asks(&stage, Method::DELETE, &page).await?;
    let truth = nobody_is_told_of_the_rest((&stage, readers), At::Own).await?;
    let root = truth.page(world.root.0);
    ensure!(root.is_some(), "nothing was left to find");
    let list = "SELECT count(*)::text FROM pages p JOIN access_lists l ON l.id = p.access_list_id
                 WHERE l.deleted_at IS NOT NULL";
    ensure!(stage.db.texts(list, &[]).await? != [Some("0".to_owned())]);
    stage.db.close().await
}
