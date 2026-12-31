//! Giving a page a new document with the same content, when its room asks for that.

use std::sync::Arc;
use std::time::Duration;

use zettel_api::VersionCause;
use zettel_collab::{
    FreshDocumentError, Position, StartOverReason, StartOverResult, StoredBody, fresh_document,
};
use zettel_db::DbError;
use zettel_db::body::{
    BodyRef, Damage, DamagedBody, NewBody, NewRevision, Opened, PageContent, Restart,
};
use zettel_doc::blocks::read;
use zettel_doc::engine::{ClientId, DocEngine as _, LoadError, OctoEngine};
use zettel_doc::schema::engine_config;

use super::damage::mark_damaged;
use super::settle::{Read, Trouble, load, read_in_turn};
use super::{Rooms, USUALLY};
use crate::Lane;

const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// Why there is no new document.
#[derive(Debug, thiserror::Error)]
enum Unmade {
    #[error(transparent)]
    Load(#[from] LoadError),
    #[error(transparent)]
    Fresh(#[from] FreshDocumentError),
}

/// `from` is the last entry, and everything is stored. The room takes nothing until this ends.
pub(super) async fn start_over(
    rooms: &Rooms,
    body: BodyRef,
    reason: StartOverReason,
    from: Position,
) -> StartOverResult {
    let page = body.page_id().0;
    let result = replace(rooms, body, reason, from).await;
    match result {
        Ok(result) => result,
        Err(Trouble::Database(DbError::OutcomeUnknown(_))) => find_out(rooms, body, from).await,
        Err(error) => {
            tracing::warn!(error = ?anyhow::Error::from(error), ?page, "a page keeps its document for now");
            StartOverResult::NotNow
        }
    }
}

async fn replace(
    rooms: &Rooms,
    body: BodyRef,
    reason: StartOverReason,
    from: Position,
) -> Result<StartOverResult, Trouble> {
    let expected = rooms.store.body_bytes(body).await? * USUALLY;
    let Read {
        opened,
        memory,
        turn: _turn,
        ..
    } = read_in_turn(rooms, body, expected).await?;
    let Opened::Body(stored) = opened else {
        return Ok(StartOverResult::NotNow);
    };
    if Position::new(stored.body.generation, stored.last) != from {
        return Ok(StartOverResult::NotNow);
    }
    let held = Arc::clone(&memory);
    let made = rooms.cpu.run(Lane::Settle, move || {
        let made = make(&stored.content);
        drop((stored, held));
        made
    });
    let new = match made.await {
        Ok(Ok(new)) => new,
        Ok(Err(error)) => {
            let page = body.page_id().0;
            tracing::error!(%error, ?page, ?reason, "a page cannot get a new document");
            give_up(rooms, body, reason, from).await;
            return Ok(StartOverResult::Impossible);
        }
        Err(panic) => return Err(panic.into()),
    };
    let revision = NewRevision {
        at: from,
        cause: VersionCause::BeforeRestart,
        content: new.content.clone(),
    };
    // Somebody replaces the text just now. The room asks again.
    let Some(turn) = rooms.versions.free(body) else {
        return Ok(StartOverResult::NotNow);
    };
    rooms.store.capture_revision(&turn, revision).await?;
    drop(turn);
    let restart = Restart { reason, from };
    let begun = rooms.store.start_over(body, restart, new).await?;
    Ok(begun.map_or(StartOverResult::NotNow, |_| StartOverResult::Done))
}

fn make(content: &StoredBody) -> Result<NewBody, Unmade> {
    let tree = load(content)?.tree().map_err(LoadError::from)?;
    let snapshot = fresh_document::<OctoEngine>(&tree, ClientId::random(), engine_config())?;
    Ok(NewBody {
        snapshot,
        content: PageContent::new(read(&tree)),
    })
}

/// A page that can have neither a snapshot nor a new document would only grow. It stays as it is, to be read,
/// until a person decides.
async fn give_up(rooms: &Rooms, body: BodyRef, reason: StartOverReason, from: Position) {
    match reason {
        StartOverReason::NoSnapshot => {
            let damaged = DamagedBody {
                generation: from.generation,
                damage: Damage::Snapshot,
            };
            mark_damaged(rooms, body, damaged).await;
        }
        StartOverReason::ManyClients => {}
    }
}

/// The answer to the commit was lost, so the database has to say which document the page has.
///
/// It may still be on its way, for as long as the database waits for its copies. Until then the old document is all that
/// anybody sees, and whoever typed in it would find it replaced later. So this does not only look: it opens the page,
/// which waits until nobody has its row, and gives no answer before that.
async fn find_out(rooms: &Rooms, body: BodyRef, from: Position) -> StartOverResult {
    loop {
        match rooms.store.open_body(body).await {
            Ok(Opened::Body(stored)) if stored.body.generation == from.generation => {
                return StartOverResult::NotNow;
            }
            Ok(Opened::Body(_) | Opened::Damaged(_) | Opened::Gone) => {
                return StartOverResult::Done;
            }
            Err(error) => {
                let page = body.page_id().0;
                tracing::warn!(error = ?anyhow::Error::from(error), ?page, "nobody knows yet which document a page has");
            }
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}
