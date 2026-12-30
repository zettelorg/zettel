//! Who somebody means that a page or a space is to be shared with.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, DisplayName, EmailAddress, Grantee, Person, Sharee, UserId, WorkspaceRole,
};

use crate::codec::decode;
use crate::one_of_several::MOST_LISTED;
use crate::tenancy::read_all;
use crate::write::WorkspaceTx;
use crate::{Candidate, DbError, Named, Refusal};

impl Refusal {
    /// For an address. It is said of an account of somebody else as well.
    pub(crate) const NOBODY_AT_ADDRESS: Self = Self::new(
        ApiErrorCode::NotFound,
        "nobody in this workspace has this email address",
    );

    /// For a name that nobody has as the whole of theirs.
    pub(crate) const NOBODY_CALLED_THIS: Self = Self::new(
        ApiErrorCode::NotFound,
        "nobody in this workspace is called just this",
    );

    pub(crate) const SEVERAL_CALLED_THIS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "several people in this workspace are called this",
    );
}

/// Finds the one line of an access list that is meant. Ask only once the caller may share what it is about.
///
/// # Errors
///
/// [`Refusal::NOBODY_AT_ADDRESS`], [`Refusal::NOBODY_CALLED_THIS`] and [`Refusal::SEVERAL_CALLED_THIS`] for a name or an
/// address that is not one member of the workspace. It lists names and addresses, so it is for whoever may read the list of the members, and `forbidden` for a guest.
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
    let nobody = || Refusal::NOBODY_AT_ADDRESS.about(Named::Address(email.clone()));
    found.map(UserId).ok_or_else(nobody)
}

/// Somebody whose name has the one in it that was asked for.
#[derive(FromRow)]
struct CandidateRow {
    id: Uuid,
    display_name: String,
    email: String,
    /// Whether that is the whole name.
    is_whole: bool,
}

impl TryFrom<CandidateRow> for Candidate {
    type Error = DbError;

    fn try_from(row: CandidateRow) -> Result<Self, DbError> {
        Ok(Self {
            person: Person {
                user_id: UserId(row.id),
                display_name: decode(row.display_name)?,
            },
            email: decode(row.email)?,
        })
    }
}

/// The one member with this whole name. A part of a name is never enough to share something with somebody, but whoever
/// has it is listed.
async fn called(tx: &mut WorkspaceTx, name: &DisplayName) -> Result<UserId, DbError> {
    let mut found: Vec<CandidateRow> = sqlx::query_as(
        "SELECT u.id, u.display_name, u.email, lower(u.display_name) = lower($2) AS is_whole
           FROM memberships m JOIN users u ON u.id = m.user_id
          WHERE m.workspace_id = $1 AND position(lower($2) IN lower(u.display_name)) > 0
          ORDER BY is_whole DESC, lower(u.display_name), u.id
          LIMIT $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(name.as_str())
    // One more than a refusal lists, which then says that there are more.
    .bind(i64::from(MOST_LISTED) + 1)
    .fetch_all(tx.conn())
    .await?;
    let whole = found.iter().filter(|one| one.is_whole).count();
    if whole == 1
        && let Some(one) = found.first()
    {
        return Ok(UserId(one.id));
    }
    let refusal = if whole > 0 {
        found.truncate(whole);
        Refusal::SEVERAL_CALLED_THIS
    } else {
        Refusal::NOBODY_CALLED_THIS
    };
    let name = name.clone();
    let candidates = read_all(found)?;
    Err(refusal.about(Named::Person { name, candidates }))
}
