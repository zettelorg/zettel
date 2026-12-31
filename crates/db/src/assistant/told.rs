//! What becomes of the workspaces that use a connection when an admin of the server changes it. Nobody in a
//! workspace did that, so it is in the log of the workspace, and whoever has it open is told.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AiConnectionId, WorkspaceId};

use super::reach::is_offered;
use crate::audit::record_apart;
use crate::codec::decode;
use crate::write::WriteTx;
use crate::{DbError, WorkspaceAudit, WorkspaceSignal};

/// What a workspace uses.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub(super) struct Use {
    workspace_id: Uuid,
    model: String,
    origin: String,
}

/// Locks a connection against everybody: no workspace chooses it, or one of its models, before this transaction is
/// over, and whoever is choosing it has finished. `false` if there is none.
pub(super) async fn lock(conn: &mut PgConnection, id: AiConnectionId) -> Result<bool, DbError> {
    let found: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM ai_connections WHERE id = $1 FOR UPDATE")
            .bind(id.0)
            .fetch_optional(conn)
            .await?;
    Ok(found.is_some())
}

/// Every workspace that uses the connection, with its model and where its text goes. Only for a connection that is
/// [`lock`]ed.
///
/// Their choices are locked as well. An admin of a workspace who is about to choose something else needs no lock of
/// this connection for it: without this the choice could go between the two looks at it, and its workspace would be
/// told that the assistant was taken away, which nobody did. Whoever comes first is waited for: an admin who did is
/// not among these any more, and one who comes later changes what this transaction leaves.
pub(super) async fn uses_of(
    conn: &mut PgConnection,
    id: AiConnectionId,
) -> Result<Vec<Use>, DbError> {
    let uses = sqlx::query_as(
        "SELECT w.workspace_id, w.model, c.origin
           FROM ai_workspaces w JOIN ai_connections c ON c.id = w.connection_id
          WHERE c.id = $1 ORDER BY w.workspace_id FOR UPDATE OF w",
    )
    .bind(id.0)
    .fetch_all(conn)
    .await?;
    Ok(uses)
}

/// Call it after the change, with what [`uses_of`] said before it. A workspace that may not use the connection any
/// more is without the assistant, like one whose model is gone: its admins choose again, also if it is given back.
/// Each of them, and each whose text goes to another address now, has a line in its log.
pub(super) async fn tell_workspaces(
    tx: &mut WriteTx,
    id: AiConnectionId,
    before: Vec<Use>,
) -> Result<(), DbError> {
    let taken_away = concat!(
        "DELETE FROM ai_workspaces w USING ai_connections c
          WHERE c.id = $1 AND w.connection_id = c.id AND ",
        is_offered!("w.workspace_id"),
        " IS NOT TRUE"
    );
    sqlx::query(taken_away)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
    let after = uses_of(tx.conn(), id).await?;
    for was in before {
        let workspace = WorkspaceId(was.workspace_id);
        let now = after
            .iter()
            .find(|now| now.workspace_id == was.workspace_id);
        let (model, origin) = match now {
            Some(now) if now.origin == was.origin => continue,
            Some(now) => (decode(was.model)?, decode(now.origin.clone())?),
            None => (decode(was.model)?, decode(was.origin)?),
        };
        let (model, origin) = (&model, &origin);
        let entry = match now {
            Some(_) => WorkspaceAudit::AssistantMoved { model, origin },
            None => WorkspaceAudit::AssistantTakenAway { model, origin },
        };
        record_apart(tx.conn(), workspace, &entry, None).await?;
        tx.signal_in(workspace, WorkspaceSignal::WorkspaceChanged);
    }
    Ok(())
}
