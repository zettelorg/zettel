//! What can be offered of a page of which some part is broken.

use anyhow::{Context as _, Result};
use zettel_api::{BodyPoint, PageId, SubpageCopy, VersionCause};
use zettel_db::body::{Damage, DamagedBody, NewRevision, Opened, PageContent, Projection, Within};
use zettel_doc::blocks::{SearchText, read};
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::open_page::load;

use super::support::{FIRST, Server, end, point};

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

/// Bytes that are no document, in the place of a snapshot of nothing.
const BREAK: &str = "UPDATE page_doc SET snapshot = 'broken' WHERE page_id = $1";
const MEND: &str = "UPDATE page_doc SET snapshot = '\\x0000' WHERE page_id = $1";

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

/// The next entry is missing, and the one after it was written by somebody who had not seen it: nothing in that one
/// tells.
const SKIP: &str = "UPDATE page_doc_update SET seq = 8 WHERE page_id = $1 AND seq = 7";

/// An entry is missing though those after it are whole, or cannot be read.
#[tokio::test]
async fn the_log_is_used_up_to_its_first_fault() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let lines = ["Three", "Four", "Five", "Six", "Seven"];
    server.write(page, &lines).await?;
    server.run(BREAK, page).await?;
    for (fault, lines) in [
        (
            SKIP,
            &[
                "Six",
                "Five",
                "Four",
                "Three",
                "The first line",
                "The second line",
            ][..],
        ),
        (
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 6",
            &["Five", "Four", "Three", "The first line", "The second line"],
        ),
        (
            "UPDATE page_doc_update SET data = 'x' WHERE page_id = $1 AND seq = 5",
            &["Four", "Three", "The first line", "The second line"],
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
    // With the snapshot it began with there is an empty page, which is no text to be had back.
    server.run(MEND, page).await?;
    assert_eq!(offered(&server, page).await?, None);
    server.close().await
}

/// What was made of the page before it broke can be newer than what the document still gives.
#[tokio::test]
async fn an_older_text_is_not_offered_in_the_place_of_a_newer_one() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three", "Four", "Five"]).await?;
    project(&server, page).await?;
    let known = (server.lines(page).await?, point(&server.read(page).await?));
    let gap = "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 4";
    server.run(gap, page).await?;
    assert_eq!(offered(&server, page).await?, Some(known));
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
        "UPDATE page_doc SET generation = 2, snapshot = 'broken' WHERE page_id = $1",
    ] {
        server.run(sql, page).await?;
    }
    assert_eq!(offered(&server, page).await?, None);
    server.close().await
}

/// Makes a snapshot of what is stored now, and forgets the entries before it, as the server does after a week.
async fn clean(server: &Server, page: PageId) -> Result<()> {
    let now = server.read(page).await?;
    let snapshot = load(&now.content, ClientId::random())?.encode_snapshot()?;
    let sql = "WITH old AS (DELETE FROM page_doc_update WHERE page_id = $1)
               UPDATE page_doc SET snapshot = $2, snapshot_seq = $3 WHERE page_id = $1";
    let stored = sqlx::query(sql)
        .bind(page.0)
        .bind(snapshot.as_bytes())
        .bind(i64::from(now.last.seq.get()));
    let stored = stored.execute(server.test_db.pool()).await?;
    assert_eq!(stored.rows_affected(), 1);
    Ok(())
}

/// Every page is like this after a week, and copies and imported pages are from the first day on.
#[tokio::test]
async fn a_snapshot_that_is_whole_is_read_with_the_entries_after_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    project(&server, page).await?;
    clean(&server, page).await?;
    let lines = ["Three", "Four", "Five", "Six", "Seven"];
    server.write(page, &lines).await?;
    for (fault, lines) in [
        // Of a server that knows more. Its text can be read all the same.
        (
            "UPDATE page_doc SET schema_version = 99 WHERE page_id = $1",
            &[
                "Seven",
                "Six",
                "Five",
                "Four",
                "Three",
                "The first line",
                "The second line",
            ][..],
        ),
        (
            SKIP,
            &[
                "Six",
                "Five",
                "Four",
                "Three",
                "The first line",
                "The second line",
            ],
        ),
        (
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 6",
            &["Five", "Four", "Three", "The first line", "The second line"],
        ),
        (
            "UPDATE page_doc_update SET data = 'x' WHERE page_id = $1 AND seq = 5",
            &["Four", "Three", "The first line", "The second line"],
        ),
        (
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 4",
            &["Three", "The first line", "The second line"],
        ),
    ] {
        server.run(fault, page).await?;
        let (text, version) = offered(&server, page)
            .await?
            .context("nothing is offered")?;
        assert_eq!(text, lines, "{fault}");
        assert_eq!(version.parts().1 as usize, lines.len(), "{fault}");
    }
    // Nothing was ever made of it, and only the snapshot is left.
    let gone = "DELETE FROM page_projection WHERE page_id = $1";
    server.run(gone, page).await?;
    server
        .run("DELETE FROM page_doc_update WHERE page_id = $1", page)
        .await?;
    let (text, version) = offered(&server, page)
        .await?
        .context("nothing is offered")?;
    assert_eq!(text, ["The first line", "The second line"]);
    assert_eq!(version.parts().1, 2);
    // Without it the page would be a part of itself, and what was made of it earlier is more.
    server.close().await
}

/// What was made of it is of a version that this server does not know. That is no reason to fail, and none to keep
/// quiet about the log.
#[tokio::test]
async fn what_nobody_here_can_read_is_not_in_the_way() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    project(&server, page).await?;
    let strange = "UPDATE page_projection SET blocks = '[{\"no\": 1}]' WHERE page_id = $1";
    server.run(strange, page).await?;
    server.run(BREAK, page).await?;
    let (text, _) = offered(&server, page)
        .await?
        .context("nothing is offered")?;
    assert_eq!(text, ["The first line", "The second line"]);
    server
        .run("DELETE FROM page_doc_update WHERE page_id = $1", page)
        .await?;
    assert_eq!(offered(&server, page).await?, None);
    server.close().await
}

/// Only a mistake at the database does this. The page would be empty from then on, and nobody would be told.
#[tokio::test]
async fn a_page_with_a_past_and_no_document_is_damaged() -> Result<()> {
    let server = Server::start().await?;
    let (db, writer) = (server.db(), server.writer());
    let gap = DamagedBody {
        generation: FIRST,
        damage: Damage::Gap,
    };
    for (page, made) in [
        (server.pages.child, "page_projection"),
        (server.pages.extended, "page_revision"),
    ] {
        // The other one has a projection already.
        if made == "page_projection" {
            project(&server, page).await?;
        }
        let body = server.body(page).await?;
        let content = PageContent::new(vec![paragraph("Precious")]);
        let at = end(&server.read(page).await?);
        let cause = VersionCause::Auto;
        let revision = NewRevision { at, cause, content };
        db.capture_revision(writer, &body, &revision).await?;
        for sql in [
            "DELETE FROM page_doc_update WHERE page_id = $1",
            "DELETE FROM page_doc WHERE page_id = $1",
            match made {
                "page_projection" => "DELETE FROM page_revision WHERE page_id = $1",
                _ => "DELETE FROM page_projection WHERE page_id = $1",
            },
        ] {
            sqlx::query(sql)
                .bind(page.0)
                .execute(server.test_db.pool())
                .await?;
        }
        assert_eq!(
            db.projected_body(&body, usize::MAX)
                .await?
                .and_then(Within::whole),
            None,
            "{made}"
        );
        let read = db.read_body(&body).await?;
        assert!(
            matches!(read, Opened::Damaged(it) if it == gap),
            "{made}: {read:?}"
        );
        let planned = db.plan_copy(&server.scope, page, SubpageCopy::None).await;
        assert!(planned.is_err(), "{made}: a copy would be empty");
        let opened = db.open_body(writer, &body).await?;
        assert!(
            matches!(opened, Opened::Damaged(it) if it == gap),
            "{made}: {opened:?}"
        );
        assert!(offered(&server, page).await?.is_some(), "{made}");
    }
    // One that nobody has ever opened has no past.
    let body = server.body(server.pages.restricted).await?;
    assert!(matches!(db.read_body(&body).await?, Opened::Body(_)));
    server.close().await
}
