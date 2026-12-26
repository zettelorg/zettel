//! Whom a change of access touches, for the signal about it.

use zettel_api::{Grantee, UserId};

use crate::write::WorkspaceTx;
use crate::{DbError, Readers};

/// Whoever is meant by a line on an access list, as it is in this transaction. Ask before a group or
/// somebody's place in it is deleted.
///
/// # Errors
///
/// Fails if the query fails.
pub async fn readers_of(tx: &mut WorkspaceTx, grantee: Grantee) -> Result<Readers, DbError> {
    let group = match grantee {
        Grantee::Everyone => return Ok(Readers::Everyone),
        Grantee::User { user_id } => return Ok(Readers::People(vec![user_id])),
        Grantee::Group { group_id } => group_id,
    };
    let members = sqlx::query_scalar(
        "SELECT user_id FROM group_members WHERE workspace_id = $1 AND group_id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(group.0)
    .fetch_all(tx.conn())
    .await?;
    Ok(Readers::People(members.into_iter().map(UserId).collect()))
}
