//! Pages that cannot be read any more.

use zettel_collab::Generation;
use zettel_db::body::{BodyRef, Damage, DamagedBody};
use zettel_doc::engine::LoadError;

use super::Rooms;

/// What is wrong with a body that the engine cannot read.
pub(crate) fn damage_of(error: &LoadError) -> Damage {
    match error {
        LoadError::Snapshot(_) => Damage::Snapshot,
        LoadError::LogEntry { .. } | LoadError::Fault(_) => Damage::Log,
    }
}

/// Stores that the engine cannot read a page, so that a person is asked what to do with it.
pub(super) async fn mark_unreadable(
    rooms: &Rooms,
    body: BodyRef,
    generation: Generation,
    error: &LoadError,
) {
    tracing::error!(%error, page = ?body.page_id().0, "a page cannot be read any more");
    let damaged = DamagedBody {
        generation,
        damage: damage_of(error),
    };
    mark_damaged(rooms, body, damaged).await;
}

/// If this cannot be stored, whoever opens the page next finds out again.
pub(super) async fn mark_damaged(rooms: &Rooms, body: BodyRef, damaged: DamagedBody) {
    if let Err(error) = rooms.store.mark_damaged(body, damaged).await {
        let page = body.page_id().0;
        tracing::error!(error = ?anyhow::Error::from(error), ?page, "a damaged page is not marked");
    }
}
