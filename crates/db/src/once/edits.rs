//! Edits of the text of pages, which a room makes and `save_bodies` stores.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AuditAction, AuditEntryId};
use zettel_collab::{BodyId, EditName, LoggedEdit, Receipt};

use super::{NamedChange, answer};
use crate::audit::record_edit;
use crate::{Db, DbError, Scope};

impl Scope {
    /// What has to be stored with an edit that this caller asks for: how they name it, and that it was made, in the
    /// line of a program.
    #[must_use]
    pub fn receipt(&self) -> Receipt {
        let account = self.user_id();
        let name = |NamedChange { key, request }| EditName {
            key,
            account,
            request,
        };
        Receipt {
            name: self.change().map(name),
            line: self.activity().map(|line| line.id),
            through: self.through(),
            ..Receipt::default()
        }
    }

    /// The same for an edit that is written to the log of the workspace as well.
    #[must_use]
    pub fn logged_receipt(&self, action: AuditAction) -> Receipt {
        let logged = LoggedEdit {
            entry: AuditEntryId::generate(),
            action,
            account: self.user_id(),
        };
        Receipt {
            logged: Some(logged),
            ..self.receipt()
        }
    }
}

impl Db {
    /// Whether the edit that this caller asks for can still be made. Nobody else may be making it at the same time,
    /// and no save with it may still run: hold its turn, and ask after the page is open.
    ///
    /// # Errors
    ///
    /// [`Refusal::DONE_ALREADY`](crate::Refusal::DONE_ALREADY) and
    /// [`Refusal::KEY_USED`](crate::Refusal::KEY_USED). Otherwise fails if a query fails.
    pub async fn is_new_edit(&self, scope: &Scope) -> Result<(), DbError> {
        let Some(NamedChange { key, request }) = scope.change() else {
            return Ok(());
        };
        let user = scope.user_id();
        let is_stored: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM done_changes WHERE user_id = $1 AND key_sha256 = $2)",
        )
        .bind(user.0)
        .bind(key.as_slice())
        .fetch_one(&self.pool)
        .await?;
        if !is_stored {
            return Ok(());
        }
        let mut conn = self.pool.acquire().await?;
        Err(answer::refusal(&mut conn, user, &key, &request)
            .await?
            .into())
    }
}

/// Stores these with the edits that they are about. There is text of other people in the same transaction, so none of
/// this may be a reason to undo it: a name that is there already stays as it is, and that of an account that is gone
/// is left out.
pub(crate) async fn store_receipts(
    conn: &mut PgConnection,
    receipts: &[(BodyId, &Receipt)],
) -> Result<(), DbError> {
    let names: Vec<EditName> = receipts.iter().filter_map(|(_, it)| it.name).collect();
    if !names.is_empty() {
        sqlx::query(
            "INSERT INTO done_changes (user_id, key_sha256, request_sha256)
             SELECT u.id, new.key, new.request
               FROM unnest($1::uuid[], $2::bytea[], $3::bytea[]) AS new (user_id, key, request)
               JOIN users u ON u.id = new.user_id
             ON CONFLICT (key_sha256, user_id) DO NOTHING",
        )
        .bind(names.iter().map(|it| it.account.0).collect::<Vec<_>>())
        .bind(names.iter().map(|it| it.key.as_slice()).collect::<Vec<_>>())
        .bind(
            names
                .iter()
                .map(|it| it.request.as_slice())
                .collect::<Vec<_>>(),
        )
        .execute(&mut *conn)
        .await?;
    }
    let lines = receipts
        .iter()
        .filter_map(|(body, it)| Some((body.workspace.0, it.line?.0)));
    let (workspaces, lines): (Vec<Uuid>, Vec<Uuid>) = lines.unzip();
    if !lines.is_empty() {
        crate::tenancy::mark_done(&mut *conn, &workspaces, &lines).await?;
    }
    // Few edits have one.
    for (body, receipt) in receipts {
        if let Some(edit) = &receipt.logged {
            record_edit(&mut *conn, *body, edit, receipt.through).await?;
        }
    }
    Ok(())
}
