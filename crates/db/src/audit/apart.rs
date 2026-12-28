//! The lines of a workspace's log that do not come from `WorkspaceTx::audit`, because nobody holds the lock of the
//! workspace when they are written.

use sqlx::PgConnection;
use zettel_api::{AuditEntryId, UserId, WorkspaceId};
use zettel_collab::{BodyId, LoggedEdit, Through};

use super::{VIA_SESSION, WorkspaceAudit, via_of};
use crate::DbError;

/// Writes a line for what somebody did who does not hold the lock of the workspace: an invite ended with the password of
/// whoever made it, a public link with the account of whoever kept it, or an admin of the server took away what the
/// assistant of the workspace used, or sends its text elsewhere. `crate::write` names the three and says what the line
/// waits for. Without an `actor` nobody in the workspace did it.
pub(crate) async fn record_apart(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    entry: &WorkspaceAudit<'_>,
    actor: Option<UserId>,
) -> Result<(), DbError> {
    let line = entry.line(workspace);
    sqlx::query(
        "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail, via)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(workspace.0)
    .bind(AuditEntryId::generate().0)
    .bind(actor.map(|actor| actor.0))
    .bind(line.action.as_str())
    .bind(line.subject)
    .bind(line.detail)
    .bind(VIA_SESSION)
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes to a workspace's log what somebody did with the text of a page. The room of the page stores that together with
/// what others have typed, so nothing here may fail: the token of a program can be gone by now, and the same line can
/// be there already.
pub(crate) async fn record_edit(
    conn: &mut PgConnection,
    body: BodyId,
    edit: &LoggedEdit,
    through: Option<Through>,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, via, token_id, token_name)
         SELECT $1, $2, u.id, $4, $5, $6, used.id,
                CASE WHEN used.id IS NOT NULL THEN coalesce(t.name, 'a token that is gone') END
           FROM users u CROSS JOIN (VALUES ($7::uuid)) AS used (id)
           LEFT JOIN api_tokens t ON t.workspace_id = $1 AND t.id = used.id
          WHERE u.id = $3
         ON CONFLICT (workspace_id, id) DO NOTHING",
    )
    .bind(body.workspace.0)
    .bind(edit.entry.0)
    .bind(edit.account.0)
    .bind(edit.action.as_str())
    .bind(body.page.0)
    .bind(via_of(through))
    .bind(through.map(|it| it.token.0))
    .execute(conn)
    .await?;
    Ok(())
}
