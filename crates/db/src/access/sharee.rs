//! Who somebody means that a page or a space is to be shared with.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, DisplayName, EmailAddress, Grantee, Sharee, UserId, WorkspaceRole};

use crate::write::WorkspaceTx;
use crate::{DbError, Unmatched};

/// How many people a refusal lists.
const MOST_LISTED: usize = 10;

/// Finds the one line of an access list that is meant. Ask only once the caller may share what it is about.
///
/// # Errors
///
/// `not_found` and `bad_request` as [`Unmatched`] for a name or an address that is not one member of the workspace. It
/// lists names and addresses, so it is for whoever may read the list of the members, and `forbidden` for a guest.
/// Whether somebody it does not know has an account here is not said. Otherwise fails if a query fails.
pub(super) async fn found(tx: &mut WorkspaceTx, who: &Sharee) -> Result<Grantee, DbError> {
    let user_id = match who {
        Sharee::Known(grantee) => return Ok(*grantee),
        Sharee::Email(email) => {
            tx.require(WorkspaceRole::Member)?;
            with_address(tx, email).await?
        }
        Sharee::Person(name) => {
            tx.require(WorkspaceRole::Member)?;
            called(tx, name).await?
        }
    };
    Ok(Grantee::User { user_id })
}

async fn with_address(tx: &mut WorkspaceTx, email: &EmailAddress) -> Result<UserId, DbError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT u.id FROM memberships m JOIN users u ON u.id = m.user_id
          WHERE m.workspace_id = $1 AND u.email = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(email.as_str())
    .fetch_optional(tx.conn())
    .await?;
    let nobody = || Unmatched {
        code: ApiErrorCode::NotFound,
        field: "email",
        message: format!(
            "nobody in this workspace has the email address {}",
            email.as_str()
        ),
    };
    Ok(found.map(UserId).ok_or_else(nobody)?)
}

/// Somebody whose name has the one in it that was asked for.
#[derive(FromRow)]
struct Candidate {
    id: Uuid,
    display_name: String,
    email: String,
    /// Whether that is the whole name.
    is_whole: bool,
}

/// The one member with this whole name. A part of a name is never enough to share something with somebody, but whoever
/// has it is listed.
async fn called(tx: &mut WorkspaceTx, name: &DisplayName) -> Result<UserId, DbError> {
    let limit = i64::try_from(MOST_LISTED + 1).map_err(|error| DbError::Internal(error.into()))?;
    let mut found: Vec<Candidate> = sqlx::query_as(
        "SELECT u.id, u.display_name, u.email, lower(u.display_name) = lower($2) AS is_whole
           FROM memberships m JOIN users u ON u.id = m.user_id
          WHERE m.workspace_id = $1 AND position(lower($2) IN lower(u.display_name)) > 0
          ORDER BY is_whole DESC, lower(u.display_name), u.id
          LIMIT $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(name.as_str())
    .bind(limit)
    .fetch_all(tx.conn())
    .await?;
    let whole = found.iter().filter(|one| one.is_whole).count();
    if whole == 1
        && let Some(one) = found.first()
    {
        return Ok(UserId(one.id));
    }
    if whole > 0 {
        found.truncate(whole);
    }
    Err(unclear(name, whole > 0, &found).into())
}

/// Why nobody was chosen, and between whom to choose.
fn unclear(name: &DisplayName, is_shared: bool, found: &[Candidate]) -> Unmatched {
    let name = name.as_str();
    let listed: Vec<String> = found
        .iter()
        .take(MOST_LISTED)
        .map(|one| {
            format!(
                "{} <{}> (`user_id` {})",
                one.display_name, one.email, one.id
            )
        })
        .collect();
    let more = if found.len() > MOST_LISTED {
        ", and more"
    } else {
        ""
    };
    let listed = listed.join(", ");
    let (code, message) = if is_shared {
        (
            ApiErrorCode::BadRequest,
            format!(
                "several people in this workspace are called \"{name}\": say which one with `email` or `user_id`: \
                 {listed}{more}"
            ),
        )
    } else if found.is_empty() {
        (
            ApiErrorCode::NotFound,
            format!("nobody in this workspace is called \"{name}\""),
        )
    } else {
        (
            ApiErrorCode::NotFound,
            format!(
                "nobody in this workspace is called just \"{name}\". If one of these is meant, say so with `email` or \
                 `user_id`: {listed}{more}"
            ),
        )
    };
    Unmatched {
        code,
        field: "person",
        message,
    }
}
