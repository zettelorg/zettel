//! Marking what one has read.

use uuid::Uuid;
use zettel_api::{ApiErrorCode, NotificationId, NotificationState, Unread};

use super::read::{count_for, counted, inbox_cte, of_entry};
use crate::access::as_reader;
use crate::comments::TO_READ_COMMENTS;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceSignal};

impl Refusal {
    /// Also for one of somebody else, and for one about a page that the caller cannot open now.
    pub const NO_NOTIFICATION: Self =
        Self::new(ApiErrorCode::NotFound, "no such notification in your inbox");
}

/// Whether a notification of the caller's inbox is unread.
const STATE: &str = concat!(
    inbox_cte!("n.id = $6"),
    " SELECT read_at IS NULL FROM inbox"
);

/// Marks those of the inbox that `$which` names with `$6`, and that are unread if `$7` and read if not, as
/// the other: `$which` says both, for `inbox_cte!`. Only what `inbox_cte!` gives: nobody marks what they cannot see.
macro_rules! mark {
    ($which:expr) => {
        concat!(
            inbox_cte!($which),
            " UPDATE notifications n SET read_at = CASE WHEN $7 THEN now() END
                FROM inbox i
               WHERE n.workspace_id = $1 AND n.id = i.notification_id
              RETURNING n.id"
        )
    };
}

/// Which notifications of the caller's inbox are marked. These are all the ways that there are.
#[derive(Debug, Clone, Copy)]
enum Which {
    /// An entry of the list: a notification, and for a mention in the text of a page the older ones that the entry stands
    /// for (`is_entry!`), by the same writer on the same page. One that came after it is not marked unseen.
    One(NotificationId),
    /// A notification and every older one.
    Through(NotificationId),
}

impl Which {
    const fn named(self) -> NotificationId {
        match self {
            Self::One(id) | Self::Through(id) => id,
        }
    }

    const fn sql(self) -> &'static str {
        /// Ids are in the order in which a workspace wrote them (`notify.rs`).
        const THROUGH: &str = mark!("n.id <= $6 AND (n.read_at IS NULL) = $7");
        const ONE: &str = mark!(concat!(of_entry!(), " AND (n.read_at IS NULL) = $7"));
        match self {
            Self::One(_) => ONE,
            Self::Through(_) => THROUGH,
        }
    }
}

/// Whether a notification that the caller names is unread, under the lock.
async fn is_unread(tx: &mut WorkspaceTx, id: NotificationId) -> Result<bool, DbError> {
    let found: Option<(bool,)> = as_reader(STATE, tx.scope())
        .bind(TO_READ_COMMENTS.as_i16())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
    let (is_unread,) = found.ok_or(Refusal::NO_NOTIFICATION)?;
    Ok(is_unread)
}

/// What became of the inbox of whoever marks something in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Inbox {
    Changed,
    /// All of them were as asked already.
    AsItWas,
}

/// Marks those that are not as asked.
async fn mark(tx: &mut WorkspaceTx, which: Which, to: NotificationState) -> Result<Inbox, DbError> {
    let from_unread = match to {
        NotificationState::Read => true,
        NotificationState::Unread => false,
    };
    let marked: Vec<(Uuid,)> = as_reader(which.sql(), tx.scope())
        .bind(TO_READ_COMMENTS.as_i16())
        .bind(which.named().0)
        .bind(from_unread)
        .fetch_all(tx.conn())
        .await?;
    Ok(if marked.is_empty() {
        Inbox::AsItWas
    } else {
        Inbox::Changed
    })
}

/// The last step: the caller hears of what changed wherever they are, and gets the count as it is then.
///
/// A mark that changes nothing is a change that was asked for, too: it is committed with its name, so that
/// the same request arriving once more is told that it is done, and does nothing to what is there by then.
async fn commit_marked(mut tx: WorkspaceTx, inbox: Inbox) -> Result<Unread, DbError> {
    match inbox {
        Inbox::Changed => {
            let user = tx.scope().user_id();
            tx.signal(WorkspaceSignal::InboxChanged(vec![user]));
        }
        Inbox::AsItWas => {}
    }
    let scope = tx.scope().clone();
    let unread = counted(tx.conn(), count_for(&scope)).await?;
    tx.commit().await?;
    Ok(unread)
}

impl Db {
    /// Marks one notification of the caller as read, or as unread again, and returns how many are unread
    /// then. The state that it has changes nothing, and nobody hears of that.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_NOTIFICATION`]. Otherwise fails if a query fails.
    pub async fn set_notification_state(
        &self,
        scope: &Scope,
        id: NotificationId,
        to: NotificationState,
    ) -> Result<Unread, DbError> {
        retry(|| self.set_notification_state_once(scope, id, to)).await
    }

    async fn set_notification_state_once(
        &self,
        scope: &Scope,
        id: NotificationId,
        to: NotificationState,
    ) -> Result<Unread, DbError> {
        let mut tx = self.write_in(scope).await?;
        is_unread(&mut tx, id).await?;
        let inbox = mark(&mut tx, Which::One(id), to).await?;
        commit_marked(tx, inbox).await
    }

    /// Marks a notification of the caller and every older one as read, and returns how many are unread then.
    /// What came after it stays as it is: whoever says "all of them" names the newest that they have seen,
    /// and what arrived meanwhile is not marked unseen. That holds for what was written after it. A
    /// notification of a page that was closed to the caller while they looked, and is open to them again when
    /// the mark arrives, is older than the one that they name, and is marked with the rest.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_NOTIFICATION`] if `through` is not in the caller's inbox. Otherwise fails if a query
    /// fails.
    pub async fn set_notifications_read(
        &self,
        scope: &Scope,
        through: NotificationId,
    ) -> Result<Unread, DbError> {
        retry(|| self.set_notifications_read_once(scope, through)).await
    }

    async fn set_notifications_read_once(
        &self,
        scope: &Scope,
        through: NotificationId,
    ) -> Result<Unread, DbError> {
        let mut tx = self.write_in(scope).await?;
        is_unread(&mut tx, through).await?;
        let to = NotificationState::Read;
        let inbox = mark(&mut tx, Which::Through(through), to).await?;
        commit_marked(tx, inbox).await
    }
}
