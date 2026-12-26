//! Looking through all pages for those that cannot be opened any more.

use std::collections::BTreeSet;

use anyhow::Result;
use zettel_api::PageId;
use zettel_db::body::{Damage, FollowUp, Inspected};
use zettel_db::{Db, Walk, connect_to_inspect};
use zettel_test_support::fixtures::Bodies;
use zettel_test_support::open_page::lines;

use super::support::Server;

async fn inspect(server: &Server, db: &Db, page: PageId) -> Result<Inspected> {
    let body = server.body(page).await?;
    Ok(db.inspect_body(&body).await?)
}

/// In a few words: `whole`, `whole, waits`, the damage, `empty` or `gone`.
fn state(found: &Inspected) -> String {
    match found {
        Inspected::Empty => "empty".to_owned(),
        Inspected::Whole {
            follow_up: FollowUp::Done,
            ..
        } => "whole".to_owned(),
        Inspected::Whole {
            follow_up: FollowUp::Waits,
            ..
        } => "whole, waits".to_owned(),
        Inspected::Damaged(damage) => damage.as_str().to_owned(),
        Inspected::Gone => "gone".to_owned(),
    }
}

#[tokio::test]
async fn every_page_is_found_once_and_said_to_be_what_it_is() -> Result<()> {
    let server = Server::start().await?;
    let db = connect_to_inspect(&server.test_db.url()).await?;
    let pages = &server.pages;
    for (page, expected) in [
        (pages.extended, "whole"),
        (pages.root, "whole"),
        (pages.child, "whole, waits"),
        (pages.shared, "whole, waits"),
        (server.bodies.damaged, "snapshot"),
        (pages.restricted, "empty"),
    ] {
        assert_eq!(state(&inspect(&server, &db, page).await?), expected);
    }
    // Nothing is missing on this one either, but some text has to go back.
    let bodies = Bodies::new(&server.test_db, &server.world.a).await?;
    bodies.note(pages.extended, "Deleted unseen").await?;
    let found = inspect(&server, &db, pages.extended).await?;
    assert_eq!(state(&found), "whole, waits");
    let Inspected::Whole { content, .. } = inspect(&server, &db, pages.child).await? else {
        panic!("not whole");
    };
    assert_eq!(lines(&content)?, ["The first line", "The second line"]);

    // In parts of any size.
    let all = "SELECT id::text FROM pages";
    let all: BTreeSet<_> = server.test_db.texts(all, &[]).await?.into_iter().collect();
    for size in [1, 3, 1000] {
        let mut walk = Walk::through_all();
        let mut found = Vec::new();
        loop {
            let part = db.next_bodies(&mut walk, size).await?;
            if part.is_empty() {
                break;
            }
            found.extend(part.iter().map(|body| Some(body.page_id().0.to_string())));
        }
        assert_eq!(found.len(), all.len(), "in parts of {size}");
        assert_eq!(found.into_iter().collect::<BTreeSet<_>>(), all);
    }
    // The pages are all in the first workspace.
    let mut other = Walk::through(server.world.b.id);
    assert!(db.next_bodies(&mut other, 10).await?.is_empty());
    assert_eq!(db.totals(other).await?.pages, 0);
    let first = Walk::through(server.world.a.id);
    let totals = db.totals(first).await?;
    assert_eq!(totals, db.totals(Walk::through_all()).await?);
    assert_eq!((totals.pages, totals.files), (all.len() as u64, 1));
    db.close().await;
    server.close().await
}

/// It would open as an empty one.
#[tokio::test]
async fn a_page_whose_document_is_missing_is_not_an_empty_one() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.extended;
    let delete = "DELETE FROM page_doc WHERE page_id = $1";
    server.run(delete, page).await?;
    let found = inspect(&server, server.db(), page).await?;
    assert_eq!(state(&found), Damage::Gap.as_str());
    let delete = "DELETE FROM page_projection WHERE page_id = $1";
    server.run(delete, page).await?;
    let found = inspect(&server, server.db(), page).await?;
    assert_eq!(state(&found), "gap", "there is an old version of it");
    server.close().await
}

/// Its rows go in parts, so for a while there is half of a page.
#[tokio::test]
async fn what_is_being_removed_is_not_damaged() -> Result<()> {
    let server = Server::start().await?;
    // It has a list of its own.
    let page = server.pages.restricted;
    let body = server.body(page).await?;
    server.write(page, &["one", "two"]).await?;
    let db = server.db();
    let first = "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 1";
    server.run(first, page).await?;
    assert_eq!(state(&db.inspect_body(&body).await?), "gap");
    for (mark, unmark) in [
        (
            "UPDATE access_lists SET deleted_at = now(), inherits_from = NULL WHERE page_id = $1",
            "UPDATE access_lists SET deleted_at = NULL WHERE page_id = $1",
        ),
        (
            "UPDATE workspaces SET deleted_at = now() WHERE id =
               (SELECT workspace_id FROM pages WHERE id = $1)",
            "UPDATE workspaces SET deleted_at = NULL WHERE id =
               (SELECT workspace_id FROM pages WHERE id = $1)",
        ),
    ] {
        server.run(mark, page).await?;
        assert_eq!(state(&db.inspect_body(&body).await?), "gone", "{mark}");
        server.run(unmark, page).await?;
        assert_eq!(state(&db.inspect_body(&body).await?), "gap");
    }
    server.run("DELETE FROM pages WHERE id = $1", page).await?;
    assert_eq!(state(&db.inspect_body(&body).await?), "gone");
    server.close().await
}
