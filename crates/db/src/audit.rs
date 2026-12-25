//! The audit log of a workspace.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AuditAction, AuditEntryId};

use crate::{DbError, Scope};

/// Writes one line. `detail` never holds a page title.
pub(crate) async fn record(
    conn: &mut PgConnection,
    actor: &Scope,
    action: AuditAction,
    subject: Option<Uuid>,
    detail: Option<&str>,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(actor.workspace_id().0)
    .bind(AuditEntryId::new().0)
    .bind(actor.user_id().0)
    .bind(action.as_str())
    .bind(subject)
    .bind(detail)
    .execute(conn)
    .await?;
    Ok(())
}
