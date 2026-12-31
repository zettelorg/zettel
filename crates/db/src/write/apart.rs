//! Writing in a workspace beside everybody who changes what it is made of.

use sqlx::PgConnection;
use zettel_api::WorkspaceId;

use super::attempts::began;
use super::commit::Open;
use super::places::Lane;
use crate::once::Unnamed;
use crate::{Committed, Db, DbError, WorkspaceSignal};

/// A write that is announced and does not hold the workspace's lock. It is for what is on pages, so that an
/// import or a move of a thousand pages holds up nobody's text, on the connections that are kept for it.
///
/// Nothing that it reads of spaces, lists and access stays true, so nobody may decide by it what is
/// allowed. Its announcements can come in another order than the commits.
#[derive(Debug)]
pub(crate) struct ApartTx {
    open: Open,
    workspace: WorkspaceId,
    signals: Vec<WorkspaceSignal>,
}

impl ApartTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        self.open.conn()
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: WorkspaceSignal) {
        self.signals.push(signal);
    }

    /// Changes nothing, and has let go of all that it locked when this is over: see [`super::undo`].
    pub(crate) async fn undo(self) {
        self.open.undo().await;
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        let committed = Committed::Workspace {
            id: self.workspace,
            signals: self.signals,
        };
        self.open.commit(committed).await
    }
}

impl Db {
    /// By the server itself, for what a room has taken long ago. What somebody asks for is not written this
    /// way: it would have no name (see `once`).
    pub(crate) async fn write_apart(&self, workspace: WorkspaceId) -> Result<ApartTx, DbError> {
        let entrance = self.places.enter(Lane::Bodies, None)?;
        let by = Unnamed::Machine.into();
        let open = Open::begin((self, entrance), by, None, began()).await?;
        Ok(ApartTx {
            open,
            workspace,
            signals: Vec::new(),
        })
    }
}
