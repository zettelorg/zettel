//! What somebody has just typed, for their next search.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::Result;

use super::marking::{marked, place};
use super::projecting::{project, text};
use super::support::{Server, end};

#[tokio::test]
async fn what_somebody_types_is_waited_for_until_an_index_can_have_it() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.child);
    let own = async || {
        let unread = db.own_changes(&server.scope).await?;
        anyhow::Ok(unread.awaited(Duration::MAX))
    };
    let read = || db.have_settled(server.world.a.id, &[page], db.mark());
    let (nothing, this) = (HashSet::new(), HashSet::from([page]));
    assert_eq!(own().await?, nothing);

    server.write(page, &["New words"]).await?;
    assert_eq!(own().await?, this);
    // Somebody else's change had the index read the page.
    read();
    assert_eq!(
        own().await?,
        this,
        "their text is not stored for search yet"
    );
    let last = end(&server.read(page).await?);
    assert!(project(&server, page, last, text(&["New words"])).await?);
    assert_eq!(own().await?, this);
    read();
    assert_eq!(own().await?, nothing);

    // Whatever they did changes no word, so no index hears of it.
    server.write(page, &["more"]).await?;
    assert_eq!(own().await?, this);
    let last = end(&server.read(page).await?);
    assert!(project(&server, page, last, text(&["New words"])).await?);
    assert_eq!(own().await?, nothing);
    server.close().await
}

/// The page is read for a comment on its words some time after the comment is there.
#[tokio::test]
async fn what_somebody_says_about_words_is_waited_for_as_well() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.child);
    server.write(page, &["words that are marked"]).await?;
    let is_waited_for = async || anyhow::Ok(!db.own_changes(&server.scope).await?.is_empty());
    let read = || db.have_settled(server.world.a.id, &[page], db.mark());
    let placed = place(&server, page).await?;
    let mark = marked(&server, page, placed.id(), 7).await?;
    server.save(&[&mark]).await?;
    let last = end(&server.read(page).await?);
    project(&server, page, last, text(&["words that are marked"])).await?;
    read();
    assert!(is_waited_for().await?);
    assert!(db.read_again_step().await?);
    assert!(is_waited_for().await?);
    read();
    assert!(!is_waited_for().await?);
    server.close().await
}
