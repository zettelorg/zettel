//! Notes of text that somebody deleted without having seen it.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use zettel_collab::{Batch, Note, NoteChange, SaveResult};
use zettel_db::body::Needs;
use zettel_test_support::open_page::{OpenPage, Tab};

use super::support::{Server, batch};

/// Ana types into a block which Bob deletes, and he had not seen it.
async fn deleted_unseen(server: &Server) -> Result<(OpenPage, Tab, Arc<Batch>)> {
    let page = server.pages.child;
    let mut open = server.open(page).await?;
    let mut ana = open.join(server.member(), 11)?;
    let mut bob = open.join(server.world.a.admin.id, 12)?;
    open.type_into_first(&mut ana, "Unseen. ")?;
    server.save_all(&mut open).await?;
    open.delete_first(&mut bob)?;
    let batch = batch(&open)?;
    Ok((open, ana, batch))
}

async fn notes(server: &Server) -> Result<Vec<Note>> {
    Ok(server.read_for_room(server.pages.child).await?.notes)
}

#[tokio::test]
async fn a_note_is_made_with_the_edit_and_goes_with_the_one_that_puts_the_text_back() -> Result<()>
{
    let server = Server::start().await?;
    let (mut open, ana, deleting) = deleted_unseen(&server).await?;
    assert!(notes(&server).await?.is_empty());
    assert_eq!(server.save(&[&deleting]).await?, [SaveResult::Saved]);

    // It comes back as the room has made it, with every field.
    let kept: Vec<_> = deleting.notes().cloned().collect();
    let stored = notes(&server).await?;
    let stored: Vec<_> = stored.into_iter().map(NoteChange::Keep).collect();
    assert_eq!(stored, kept);
    let [NoteChange::Keep(note)] = &kept[..] else {
        anyhow::bail!("not one note: {kept:?}");
    };
    assert_eq!(
        (note.text.text.as_str(), note.key.client),
        ("Unseen. ", ana.client)
    );

    // A server that starts now has to open the page for it.
    let behind = server.db().bodies_behind(None, 100).await?;
    let page = server.pages.child;
    let mut found = behind.iter().filter(|page_| page_.body.page_id() == page);
    assert_eq!(found.next().context("not behind")?.needs, Needs::Room);

    // Nobody puts it back in time, so the room does.
    open.ended(deleting.ended(SaveResult::Saved));
    open.wait(Duration::from_secs(11));
    let restoring = batch(&open)?;
    assert!(
        restoring
            .notes()
            .any(|change| matches!(change, NoteChange::Forget(_)))
    );
    assert_eq!(server.save(&[&restoring]).await?, [SaveResult::Saved]);
    assert!(notes(&server).await?.is_empty());
    let lines = server.lines(page).await?;
    assert!(lines.iter().any(|line| line == "Unseen."), "{lines:?}");

    // The first save again, whose answer was lost: its rows are there, and the note stays away.
    assert_eq!(server.save(&[&deleting]).await?, [SaveResult::Saved]);
    assert!(notes(&server).await?.is_empty());
    server.close().await
}

#[tokio::test]
async fn a_note_gets_shorter_and_keeps_its_name_and_its_age() -> Result<()> {
    let server = Server::start().await?;
    let (mut open, mut ana, deleting) = deleted_unseen(&server).await?;
    server.save(&[&deleting]).await?;
    open.ended(deleting.ended(SaveResult::Saved));
    let before = notes(&server).await?;
    let found_at = "SELECT found_at::text FROM page_doc_unseen WHERE page_id = $1::uuid";
    let page = server.pages.child.0.to_string();
    let was_found = server.test_db.texts(found_at, &[&page]).await?;

    // Ana, who does not know yet, deletes two letters in the middle.
    open.delete_in_first(&mut ana, 2..4)?;
    let erasing = batch(&open)?;
    assert_eq!(server.save(&[&erasing]).await?, [SaveResult::Saved]);
    let after = notes(&server).await?;
    assert_eq!((before.len(), after.len()), (1, 1));
    assert_eq!(after[0].key, before[0].key);
    assert_eq!(after[0].text.text, "Unen. ");
    assert_eq!(after[0].text.clocks.len(), 2, "with a hole");
    assert_eq!(server.test_db.texts(found_at, &[&page]).await?, was_found);

    // The first save once more does not bring the letters back.
    server.save(&[&deleting]).await?;
    assert_eq!(notes(&server).await?, after);
    server.close().await
}
