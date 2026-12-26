//! What somebody may do on a page, asked for a connection that is open already.

use zettel_api::AccessLevel;
use zettel_collab::CloseReason;
use zettel_db::{Db, DbError, PagePlace};

use super::watch::Visitor;

/// Why a look says nothing about the level.
#[derive(Debug)]
pub(super) enum NoLevel {
    /// The session or token is not there any more.
    SignedOut,
    /// Not a member any more, or not a reader of this page. Which of the two is not told apart.
    Forbidden,
    /// The database does not answer.
    Unknown(DbError),
}

impl From<DbError> for NoLevel {
    fn from(error: DbError) -> Self {
        match error {
            DbError::Refused(_) => Self::Forbidden,
            DbError::Constraint { .. }
            | DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Internal(_) => Self::Unknown(error),
        }
    }
}

/// Looks up the credential, the membership and the page, at this moment. A page in the trash can only be
/// read.
pub(super) async fn look(db: &Db, visitor: &Visitor) -> Result<AccessLevel, NoLevel> {
    let page = async {
        let scope = db.enter(&visitor.caller, visitor.workspace).await?;
        db.page_access(&scope, visitor.page, AccessLevel::View)
            .await
    };
    let (found, access) = tokio::join!(db.revalidate(&visitor.caller), page);
    if found?.is_none() {
        return Err(NoLevel::SignedOut);
    }
    let access = access?;
    Ok(match access.place() {
        PagePlace::Live => access.level(),
        PagePlace::InTrash => access.level().min(AccessLevel::View),
    })
}

/// For somebody who is not on the page yet: they come again when the database does.
pub(super) fn turned_away(error: DbError) -> CloseReason {
    tracing::warn!(error = ?anyhow::Error::from(error), "somebody cannot open a page now");
    CloseReason::Restarting
}
