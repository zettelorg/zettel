//! Marking what one has read.

use uuid::Uuid;
use zettel_api::{ApiErrorCode, NotificationId, NotificationState, Unread};

use super::read::{count_for, counted, inbox_cte};
use crate::access::as_reader;
use crate::approval::InboxDeed;
use crate::codec::decode;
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
    inbox_cte!(),
    " SELECT read_at IS NULL FROM inbox WHERE notification_id = $6"
);

/// Marks those of the inbox that `$which` names with `$6`, and that are unread if `$7` and read if not, as
/// the other. Only what `inbox_cte!` gives: nobody marks what they cannot see.
macro_rules! mark {
    ($which:literal) => {
        concat!(
            inbox_cte!(),
            " UPDATE notifications n SET read_at = CASE WHEN $7 THEN now() END
                FROM inbox i
               WHERE n.workspace_id = $1 AND n.id = i.notification_id AND ",
            $which,
            " AND (i.read_at IS NULL) = $7
              RETURNING n.id"
        )
    };
}

const ONE: &str = mark!("i.notification_id = $6");
/// A notification and every older one. Ids are in the order in which a workspace wrote them (`notify.rs`).
const THROUGH: &str = mark!("i.notification_id <= $6");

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

/// Marks, and returns how many it were.
async fn mark(
    tx: &mut WorkspaceTx,
    sql: &'static str,
    id: NotificationId,
    to: NotificationState,
) -> Result<u32, DbError> {
    let from_unread = match to {
        NotificationState::Read => true,
        NotificationState::Unread => false,
    };
    let marked: Vec<(Uuid,)> = as_reader(sql, tx.scope())
        .bind(TO_READ_COMMENTS.as_i16())
        .bind(id.0)
        .bind(from_unread)
        .fetch_all(tx.conn())
        .await?;
    decode(marked.len())
}

/// The last step: the caller hears of it wherever they are, and gets the count as it is then.
async fn commit_marked(mut tx: WorkspaceTx, deed: InboxDeed) -> Result<Unread, DbError> {
    tx.tell_inbox(deed);
    let user = tx.scope().user_id();
    tx.signal(WorkspaceSignal::InboxChanged(vec![user]));
    let scope = tx.scope().clone();
    let unread = counted(tx.conn(), count_for(&scope)).await?;
    tx.commit().await?;
    Ok(unread)
}

impl Db {
    /// Marks one notification of the caller as read, or as unread again, and returns how many are unread
    /// then. The state that it has changes nothing.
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
        let is_as_asked = match (is_unread(&mut tx, id).await?, to) {
            (true, NotificationState::Unread) | (false, NotificationState::Read) => true,
            (true, NotificationState::Read) | (false, NotificationState::Unread) => false,
        };
        if is_as_asked {
            return counted(tx.conn(), count_for(scope)).await;
        }
        let count = mark(&mut tx, ONE, id, to).await?;
        let deed = match to {
            NotificationState::Read => InboxDeed::MarkRead { count },
            NotificationState::Unread => InboxDeed::MarkUnread,
        };
        commit_marked(tx, deed).await
    }

    /// Marks a notification of the caller and every older one as read, and returns how many are unread then.
    /// What came after it stays as it is: whoever says "all of them" names the newest that they have seen,
    /// and what arrived meanwhile is not marked unseen.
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
        let count = mark(&mut tx, THROUGH, through, NotificationState::Read).await?;
        if count == 0 {
            return counted(tx.conn(), count_for(scope)).await;
        }
        commit_marked(tx, InboxDeed::MarkRead { count }).await
    }
}
