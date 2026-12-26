//! A new document for a page, in the place of exactly the one that it was made from.

use anyhow::{Context as _, Result};
use zettel_api::{Block, PageId};
use zettel_collab::{Generation, LogSeq, Position, SaveResult, StartOverReason};
use zettel_db::body::{NewBody, PageContent, Restart};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_doc::blocks::seed;
use zettel_test_support::fixtures::paragraph;

use super::support::{FIRST, Server, batch, end};

fn new_body(lines: &[&str]) -> Result<NewBody> {
    let blocks: Vec<Block> = lines.iter().map(|line| paragraph(line)).collect();
    Ok(NewBody {
        snapshot: seed(&blocks)?,
        content: PageContent::new(blocks),
    })
}

fn room(from: Position) -> Restart {
    Restart::Room {
        reason: StartOverReason::ManyClients,
        from,
    }
}

async fn start_over(
    server: &Server,
    page: PageId,
    restart: Restart,
    lines: &[&str],
) -> Result<Option<Position>> {
    let body = server.body(page).await?;
    let new = new_body(lines)?;
    let started = server
        .db()
        .start_over(server.writer(), &body, restart, &new);
    Ok(started.await?)
}

#[tokio::test]
async fn a_page_starts_over_from_exactly_the_state_that_was_read() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let was = end(&server.read(page).await?);
    let (mut open, mut tab) = server.typist(page, 11).await?;
    open.type_line(&mut tab, "Too late")?;
    let late = batch(&open)?;

    // Somebody has saved an entry since.
    server.write(page, &["Meanwhile"]).await?;
    assert_eq!(start_over(&server, page, room(was), &["New"]).await?, None);
    let now = end(&server.read(page).await?);
    for other in [
        Position {
            generation: Generation::new(2),
            ..now
        },
        Position {
            writer: was.writer,
            ..now
        },
    ] {
        assert_eq!(
            start_over(&server, page, room(other), &["New"]).await?,
            None,
            "{other:?}"
        );
    }
    // It is not damaged, so there is nothing to recover.
    let recovery = Restart::Recovery { damaged: FIRST };
    assert_eq!(start_over(&server, page, recovery, &["New"]).await?, None);
    assert_eq!(server.lines(page).await?.len(), 3);

    let mut signals = server.db().signals();
    let new = start_over(&server, page, room(now), &["New"])
        .await?
        .context("it has not")?;
    assert_eq!(
        (new.generation, new.seq),
        (Generation::new(2), LogSeq::START)
    );
    assert_eq!(new.writer, server.writer().epoch());
    let read = server.read(page).await?;
    assert_eq!((end(&read), read.content.log.len()), (new, 0));
    assert_eq!(server.lines(page).await?, ["New"]);
    assert_eq!(
        server.log(page).await?.len(),
        3,
        "the old entries stay for a week"
    );
    let body = server.body(page).await?;
    let projected = server
        .db()
        .projected_body(&body)
        .await?
        .context("projected")?;
    assert_eq!(projected.version, new.into());
    let told = signals.try_recv()?;
    let Committed::Workspace { signals, .. } = &*told else {
        anyhow::bail!("{told:?}");
    };
    assert!(
        signals.contains(&WorkspaceSignal::BodyProjected(page)),
        "{signals:?}"
    );

    // What was typed on the old document is refused, and the new one takes edits.
    assert_eq!(server.save(&[&late]).await?, [SaveResult::Replaced]);
    server.write(page, &["More"]).await?;
    assert_eq!(server.lines(page).await?, ["More", "New"]);
    assert_eq!(
        start_over(&server, page, room(now), &["Again"]).await?,
        None
    );
    server.close().await
}

/// The last entry is in the snapshot, and its row is gone.
#[tokio::test]
async fn a_page_whose_entries_were_cleaned_away_starts_over() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.extended;
    let now = end(&server.read(page).await?);
    assert_eq!(server.log(page).await?, []);
    assert!(
        start_over(&server, page, room(now), &["New"])
            .await?
            .is_some()
    );
    server.close().await
}

#[tokio::test]
async fn a_page_does_not_start_over_while_text_has_to_go_back() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.shared;
    let now = end(&server.read(page).await?);
    assert_eq!(start_over(&server, page, room(now), &["New"]).await?, None);
    server
        .run("DELETE FROM page_doc_unseen WHERE page_id = $1", page)
        .await?;
    assert!(
        start_over(&server, page, room(now), &["New"])
            .await?
            .is_some()
    );
    server.close().await
}

#[tokio::test]
async fn a_recovered_page_keeps_what_could_not_be_read() -> Result<()> {
    let server = Server::start().await?;
    // A page with entries and a note, whose snapshot is broken.
    let page = server.pages.shared;
    server
        .run(
            "UPDATE page_doc SET snapshot = 'broken', damage = 'snapshot' WHERE page_id = $1",
            page,
        )
        .await?;
    let damaged = Restart::Recovery {
        damaged: Generation::new(2),
    };
    assert_eq!(start_over(&server, page, damaged, &["Kept"]).await?, None);
    let damaged = Restart::Recovery { damaged: FIRST };
    let new = start_over(&server, page, damaged, &["Kept"])
        .await?
        .context("not recovered")?;
    assert_eq!(new.generation, Generation::new(2));
    assert_eq!(server.lines(page).await?, ["Kept"]);
    let kept = "SELECT generation || ' ' || convert_from(snapshot, 'UTF8') || ' ' || damage
                  FROM page_doc_damaged WHERE page_id = $1::uuid";
    let kept = server.test_db.texts(kept, &[&page.0.to_string()]).await?;
    assert_eq!(kept, [Some("1 broken snapshot".to_owned())]);
    assert_eq!(server.log(page).await?, [(1, 1)]);

    // Its author was told that this is saved, and the room of the new document puts it back.
    let opened = server.read_for_room(page).await?;
    let notes: Vec<_> = opened
        .notes
        .iter()
        .map(|note| note.text.text.as_str())
        .collect();
    assert_eq!(notes, ["Absent: nobody"]);
    let mut open = zettel_test_support::open_page::OpenPage::new(opened)?;
    open.wait(std::time::Duration::from_secs(11));
    server.save_all(&mut open).await?;
    let mut lines = server.lines(page).await?;
    lines.sort();
    assert_eq!(lines, ["Absent: nobody", "Kept"]);
    assert!(server.read_for_room(page).await?.notes.is_empty());
    // Once is enough.
    assert_eq!(start_over(&server, page, damaged, &["Twice"]).await?, None);
    server.close().await
}
