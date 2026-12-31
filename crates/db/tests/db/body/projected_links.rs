//! The links of a page to others, which are read out of its content.

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{Block, BlockContent, PageId};
use zettel_db::DbError;
use zettel_db::body::Within;
use zettel_test_support::fixtures::Tree;

use super::projecting::{at, project};
use super::support::{Server, end};

async fn linked_from(server: &Server, page: PageId) -> Result<Vec<Uuid>> {
    let targets = sqlx::query_scalar(
        "SELECT target_page_id FROM page_link WHERE source_page_id = $1 ORDER BY target_page_id",
    );
    Ok(targets
        .bind(page.0)
        .fetch_all(server.test_db.pool())
        .await?)
}

fn linking(pages: &[PageId]) -> Vec<Block> {
    let block = |page: &PageId| Block::new(BlockContent::PageLink { page_id: *page });
    pages.iter().map(block).collect()
}

#[tokio::test]
async fn links_are_those_of_the_content_to_pages_that_are_there() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    let page = pages.child;
    server.write(page, &["Three"]).await?;
    let last = end(&server.read(page).await?);
    let tree = Tree::new(&server.test_db, &server.world.b);
    let space = tree.team_space("Elsewhere").await?;
    let elsewhere = tree.page(space.top(), "Elsewhere").await?;
    // `child` links to `extended` already.
    assert_eq!(linked_from(&server, page).await?, [pages.extended.0]);

    let named = [
        pages.root,
        pages.extended,
        elsewhere,
        PageId::generate(),
        pages.root,
    ];
    assert!(project(&server, page, at(last, 1), linking(&named)).await?);
    let mut expected = [pages.root.0, pages.extended.0];
    expected.sort_unstable();
    assert_eq!(linked_from(&server, page).await?, expected);

    assert!(project(&server, page, at(last, 2), linking(&[pages.root])).await?);
    assert_eq!(linked_from(&server, page).await?, [pages.root.0]);
    // An older one changes no links either.
    assert!(!project(&server, page, at(last, 1), linking(&named)).await?);
    assert_eq!(linked_from(&server, page).await?, [pages.root.0]);
    assert!(project(&server, page, last, Vec::new()).await?);
    assert!(linked_from(&server, page).await?.is_empty());
    server.close().await
}

/// Whoever deletes pages has locked some and waits for others. A projection that waited for one of the
/// first, with its own page locked, would never end.
#[tokio::test]
async fn a_link_to_a_page_that_is_being_deleted_is_left_for_later() -> Result<()> {
    let server = Server::start().await?;
    let (page, target) = (server.pages.child, server.pages.root);
    let last = end(&server.read(page).await?);
    let mut deleting = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM pages WHERE id = $1 FOR UPDATE")
        .bind(target.0)
        .execute(&mut *deleting)
        .await?;
    let refused = project(&server, page, last, linking(&[target])).await;
    assert!(
        matches!(refused, Err(DbError::Unavailable(_))),
        "{refused:?}"
    );
    // It gave up at once, and not after a while in which the two could have waited for each other.
    let why = format!(
        "{:#}",
        anyhow::Error::from(refused.err().context("refused")?)
    );
    assert!(why.contains("could not obtain lock"), "{why}");
    let body = server.body(page).await?;
    assert_eq!(
        server
            .db()
            .projected_body(&body, usize::MAX)
            .await?
            .and_then(Within::whole),
        None,
        "nothing is stored"
    );
    deleting.rollback().await?;
    assert!(project(&server, page, last, linking(&[target])).await?);
    // One that is there already needs no lock.
    let mut deleting = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM pages WHERE id = $1 FOR UPDATE")
        .bind(target.0)
        .execute(&mut *deleting)
        .await?;
    drop(deleting);
    assert_eq!(linked_from(&server, page).await?, [target.0]);
    server.close().await
}
