//! What a server does by itself, while a deleted workspace is still being removed.

use anyhow::{Context as _, Result, ensure};
use zettel_api::WorkspaceId;
use zettel_db::body::Started;

/// Fails if there is something to do for another workspace than `other`, or nothing for that one.
pub(super) async fn are_for_others(started: &Started, other: WorkspaceId) -> Result<()> {
    let behind = started.db.bodies_behind(None, 1000).await?;
    ensure!(!behind.is_empty(), "no page is behind in the other one");
    for behind in behind {
        ensure!(behind.body.workspace_id() == other, "{behind:?}");
    }
    started.db.clean_log(&started.writer).await?;
    let import = started.db.claim_import(&started.writer).await?;
    let import = import.context("there is no import to do in the other one")?;
    ensure!(import.workspace_id() == other, "{import:?}");
    Ok(())
}
