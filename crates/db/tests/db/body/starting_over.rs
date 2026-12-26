//! A new document for a page, in the place of exactly the one that it was made from.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, Block, PageId};
use zettel_collab::{Generation, LogSeq, Position, SaveResult, StartOverReason};
use zettel_db::approval::Deed;
use zettel_db::body::{
    Beginning, NewBody, NewRevision, Opened, PageContent, Projection, Recovery, Restart,
    RevisionCause,
};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_doc::blocks::seed;
use zettel_test_support::fixtures::paragraph;

use super::support::{FIRST, Server, batch, end};
use crate::approver::Always;
use crate::support::{refused_as, scope};

fn new_body(lines: &[&str]) -> Result<NewBody> {
    let blocks: Vec<Block> = lines.iter().map(|line| paragraph(line)).collect();
    Ok(NewBody {
        snapshot: seed(&blocks)?,
        content: PageContent::new(blocks),
    })
}

fn room(from: Position) -> Restart {
    Restart {
        reason: StartOverReason::ManyClients,
        from,
    }
}

fn empty(damaged: Generation) -> Recovery {
    Recovery {
        damaged,
        with: Beginning::Empty,
        kept: None,
    }
}

/// Recovers a page in the name of the member.
async fn recover(
    server: &Server,
    page: PageId,
    damaged: Generation,
    lines: &[&str],
) -> Result<Option<Position>> {
    let (new, recovery) = (new_body(lines)?, empty(damaged));
    let (db, writer) = (server.db(), server.writer());
    let recovered = db.recover_body(writer, &server.scope, page, &recovery, &new);
    Ok(recovered.await?)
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
    assert_eq!(recover(&server, page, FIRST, &["New"]).await?, None);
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
    assert_eq!(projected.at, new.into());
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

/// A save is between its rows and its `COMMIT`. A page that started over meanwhile would have the old text,
/// and the save would be called "Saved".
#[tokio::test]
async fn a_page_does_not_start_over_beside_a_save() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let from = end(&server.read(page).await?);
    let mut saving = server.test_db.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM page_doc WHERE page_id = $1 FOR NO KEY UPDATE",
        "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, writer)
         SELECT workspace_id, page_id, generation, 3, data, writer
           FROM page_doc_update WHERE page_id = $1 AND seq = 2",
    ] {
        sqlx::query(sql).bind(page.0).execute(&mut *saving).await?;
    }
    let saved = async {
        server.until_somebody_waits().await?;
        anyhow::Ok(saving.commit().await?)
    };
    let (over, saved) = tokio::join!(start_over(&server, page, room(from), &["Old"]), saved);
    saved?;
    assert_eq!(over?, None, "an entry has come since");
    assert_eq!(server.log(page).await?.len(), 3);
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
    let other = Generation::new(2);
    assert_eq!(recover(&server, page, other, &["Kept"]).await?, None);
    let mut signals = server.db().signals();
    let new = recover(&server, page, FIRST, &["Kept"]).await?;
    let new = new.context("not recovered")?;
    let told = signals.try_recv()?;
    let Committed::Workspace { signals, .. } = &*told else {
        anyhow::bail!("{told:?}");
    };
    assert_eq!(signals[0], WorkspaceSignal::BodyProjected(page));
    assert!(
        matches!(signals[1], WorkspaceSignal::Pages(_)),
        "{signals:?}"
    );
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
    assert_eq!(recover(&server, page, FIRST, &["Twice"]).await?, None);
    server.close().await
}

/// Only the projection has the text that can still be read, and it is overwritten. So whoever begins with an
/// empty page does not throw it away.
#[tokio::test]
async fn what_could_still_be_read_stays_as_a_version() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Eggs"]).await?;
    let body = server.body(page).await?;
    let projection = Projection {
        at: end(&server.read(page).await?),
        content: PageContent::new(vec![paragraph("Eggs")]),
    };
    let (db, writer) = (server.db(), server.writer());
    assert!(db.store_projection(writer, &body, &projection).await?);
    for sql in [
        "UPDATE page_doc SET snapshot = 'broken', damage = 'snapshot' WHERE page_id = $1",
        "UPDATE page_doc_update SET data = 'broken' WHERE page_id = $1",
    ] {
        server.run(sql, page).await?;
    }
    let good = db.last_good(&body).await?.context("nothing is left")?;
    let kept = NewRevision {
        at: Position::from(good.version.on(page)),
        cause: RevisionCause::BeforeRestart,
        content: PageContent::new(good.blocks),
    };
    let id = page.0.to_string();
    let versions = async || {
        let versions = "SELECT generation || ' ' || seq || ' ' || cause || ' ' || blocks::text
                          FROM page_revision WHERE page_id = $1::uuid";
        server.test_db.texts(versions, &[&id]).await
    };
    let new = new_body(&[])?;
    // One that does not happen keeps nothing.
    for (damaged, is_done) in [(Generation::new(2), false), (FIRST, true)] {
        let recovery = Recovery {
            kept: Some(kept.clone()),
            ..empty(damaged)
        };
        let begun = db.recover_body(writer, &server.scope, page, &recovery, &new);
        assert_eq!(begun.await?.is_some(), is_done);
        assert_eq!(versions().await?.len(), usize::from(is_done));
    }
    assert!(server.lines(page).await?.is_empty());
    let version = versions().await?.remove(0).context("no text")?;
    let begins = format!("1 {} before_restart ", projection.at.seq.get());
    assert!(version.starts_with(&begins), "{version}");
    assert!(version.contains("Eggs"), "{version}");
    server.close().await
}

/// It takes what every other change of the page does: the right to edit, and somebody who agrees if a program
/// asks for it.
#[tokio::test]
async fn a_page_is_recovered_only_by_those_who_may_change_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.bodies.damaged;
    let (db, writer) = (server.db(), server.writer());
    let new = new_body(&["Kept"])?;
    let a = &server.world.a;
    let recovery = Recovery {
        damaged: FIRST,
        with: Beginning::AsItWas(serde_json::from_value("2026-12-25T15:04:05Z".into())?),
        kept: None,
    };
    let approver = Always::new(false);
    let guest = scope(db, &a.guest, a.id).await?;
    let stranger = scope(db, &server.world.b.member, server.world.b.id).await?;
    let asking = server.scope.clone().asking(approver.clone());
    for (who, code) in [
        (&guest, ApiErrorCode::Forbidden),
        (&stranger, ApiErrorCode::NotFound),
        (&asking, ApiErrorCode::Conflict),
    ] {
        let refused = db.recover_body(writer, who, page, &recovery, &new).await;
        assert_eq!(refused_as(refused), Some(code));
    }
    let [
        Deed::Recover {
            page: told, with, ..
        },
    ] = &approver.asked()[..]
    else {
        anyhow::bail!("{approver:?}");
    };
    assert_eq!(*with, recovery.with);
    let title = told.titles.last().context("no title")?;
    assert_eq!(title.name.as_str(), "Broken");
    let body = server.body(page).await?;
    let read = db.read_body(&body).await?;
    assert!(matches!(read, Opened::Damaged(_)), "{read:?}");

    let asking = server.scope.clone().asking(Always::new(true));
    let recovered = db
        .recover_body(writer, &asking, page, &recovery, &new)
        .await?;
    assert!(recovered.is_some());
    assert_eq!(server.lines(page).await?, ["Kept"]);
    server.close().await
}
