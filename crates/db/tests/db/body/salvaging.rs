//! What can be offered of a page whose snapshot is broken and whose log is not.

use anyhow::{Context as _, Result};
use zettel_api::{BodyPoint, PageId};
use zettel_db::body::{PageContent, Projection};
use zettel_doc::blocks::{SearchText, read};
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::open_page::load;

use super::support::{Server, end, point};

/// The text that is offered, and which version that is.
async fn offered(server: &Server, page: PageId) -> Result<Option<(Vec<String>, BodyPoint)>> {
    let body = server.body(page).await?;
    let good = server.db().last_good(&body).await?;
    Ok(good.map(|good| {
        let text = SearchText::of(&good.blocks);
        let lines = text.to_stored().lines().map(str::to_owned).collect();
        (lines, good.version.on(page))
    }))
}

/// Makes the projection of what is stored now, as the server does.
async fn project(server: &Server, page: PageId) -> Result<()> {
    let read_now = server.read(page).await?;
    let document = load(&read_now.content, ClientId::random())?;
    let projection = Projection {
        at: end(&read_now),
        content: PageContent::new(read(&document.tree()?)),
    };
    let body = server.body(page).await?;
    let stored = server
        .db()
        .store_projection(server.writer(), &body, &projection);
    assert!(stored.await?);
    Ok(())
}

const BREAK: &str = "UPDATE page_doc SET damage = 'checksum' WHERE page_id = $1";
const MEND: &str = "UPDATE page_doc SET damage = NULL WHERE page_id = $1";

#[tokio::test]
async fn the_log_gives_what_nothing_was_made_of_yet() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    // Nothing at all was made of it, and then of an earlier entry.
    for is_projected in [false, true] {
        if is_projected {
            server.run(MEND, page).await?;
            project(&server, page).await?;
        }
        server.write(page, &["Told saved"]).await?;
        let last = point(&server.read(page).await?);
        let lines = server.lines(page).await?;
        server.run(BREAK, page).await?;
        let offered = offered(&server, page).await?;
        assert_eq!(offered, Some((lines, last)), "projected: {is_projected}");
    }
    server.close().await
}

/// An entry cannot be read, or is missing.
#[tokio::test]
async fn the_log_is_used_up_to_its_first_fault() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three", "Four", "Five"]).await?;
    server.run(BREAK, page).await?;
    for (fault, lines) in [
        (
            "UPDATE page_doc_update SET data = 'x' WHERE page_id = $1 AND seq = 5",
            &["Four", "Three", "The first line", "The second line"][..],
        ),
        (
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 4",
            &["Three", "The first line", "The second line"],
        ),
    ] {
        server.run(fault, page).await?;
        let (text, _) = offered(&server, page)
            .await?
            .context("nothing is offered")?;
        assert_eq!(text, lines);
    }
    let first = "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 1";
    server.run(first, page).await?;
    assert_eq!(offered(&server, page).await?, None);
    server.close().await
}

/// It began with a snapshot, which the log does not have. Its entries alone would be a page without most of
/// its text, and look like a newer version of it.
#[tokio::test]
async fn a_log_that_did_not_begin_empty_is_not_offered() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    project(&server, page).await?;
    let begun = serde_json::to_string(&[paragraph("It began with this")])?;
    let begin = "UPDATE page_projection SET seq = 0, blocks = $2::jsonb WHERE page_id = $1::uuid";
    let id = page.0.to_string();
    assert_eq!(server.test_db.run(begin, &[&id, &begun]).await?, 1);
    server.run(BREAK, page).await?;
    let (text, version) = offered(&server, page)
        .await?
        .context("nothing is offered")?;
    assert_eq!(
        (text, version.parts().1),
        (vec!["It began with this".to_owned()], 0)
    );

    // Nor that of a later document of which nothing was made.
    let page = server.pages.shared;
    for sql in [
        "UPDATE page_doc_update SET generation = 2 WHERE page_id = $1",
        "UPDATE page_doc SET generation = 2, damage = 'checksum' WHERE page_id = $1",
    ] {
        server.run(sql, page).await?;
    }
    assert_eq!(offered(&server, page).await?, None);
    server.close().await
}
