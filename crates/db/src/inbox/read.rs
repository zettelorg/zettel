//! The inbox of one person in a workspace, and how much of it they have not read.

use futures_util::future::try_join_all;
use sqlx::postgres::{PgArguments, PgExecutor};
use sqlx::query::QueryAs;
use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, Postgres};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, CommentNames, Notification, NotificationAbout, NotificationId, NotificationKind,
    NotificationList, NotificationState, NotifiedPage, PageId, ThreadId, Unread, UnreadWorkspace,
    WorkspaceId,
};

use crate::access::{as_person, as_reader};
use crate::codec::decode;
use crate::comments::{SaidRow, Stored, TO_READ_COMMENTS, shown};
use crate::{Db, DbError, Scope, SessionPrincipal};

/// `inbox`: what the caller of [`as_reader`] was told in the workspace `$1`, each with its page as it is called
/// now and with its comment, of the pages that are not in the trash and on which they have the level `$5`,
/// which is [`TO_READ_COMMENTS`]. A statement goes on after it with `SELECT`, with values from `$6`.
///
/// `$which` is what follows the `WHERE` of their notifications `n`, up to an `ORDER BY`. These are found first, and then
/// what each is about, one by one: the two `OFFSET 0` keep Postgres to that, and a `LIMIT` ends it. Otherwise it reads
/// every thread of the workspace for the newest fifty.
///
/// This is the one way to the notifications of a person: the list, the count and whoever marks one begin with
/// it. Its comments come by `readable_comments!`, which is what lets anybody at a comment, so nothing is shown
/// or counted of a page that the caller cannot open at this moment, whatever they could do when the row was
/// written.
macro_rules! inbox_cte {
    ($which:literal) => {
        concat!(
            $crate::access::readable_cte!(),
            ", inbox AS (
               SELECT n.id AS notification_id, n.kind, n.read_at, n.created_at AS at, about.*
                 FROM (
                   SELECT * FROM notifications n
                    WHERE n.workspace_id = $1 AND n.user_id = $2 AND ",
            $which,
            " OFFSET 0
                 ) n CROSS JOIN LATERAL (
                   SELECT p.id AS page_id, p.title, p.icon, t.id AS thread_id, ",
            $crate::access::readable_level!("p.access_list_id"),
            " AS reader, ",
            $crate::comments::said_columns!(),
            "
                     FROM ",
            $crate::comments::readable_comments!("$5"),
            "
                    WHERE p.workspace_id = $1 AND p.id = n.page_id AND p.trashed_at IS NULL
                      AND t.id = n.thread_id AND c.id = n.comment_id OFFSET 0
                 ) about
             )"
        )
    };
}
pub(super) use inbox_cte;

/// One part of the inbox, newest first: what is older than `$6`, or from the newest on, in the state `$7` or
/// in any, and at most `$8`.
const LIST: &str = concat!(
    inbox_cte!(
        "($6::uuid IS NULL OR n.id < $6) AND ($7::bool IS NULL OR (n.read_at IS NULL) = $7) ORDER BY n.id DESC"
    ),
    " SELECT * FROM inbox ORDER BY notification_id DESC LIMIT $8"
);

/// How many of the inbox are unread, of at most `$6`.
const COUNT: &str = concat!(
    inbox_cte!("n.read_at IS NULL"),
    " SELECT count(*) FROM (SELECT 1 FROM inbox LIMIT $6) unread"
);

#[derive(FromRow)]
struct Row {
    notification_id: Uuid,
    kind: String,
    read_at: Option<OffsetDateTime>,
    at: OffsetDateTime,
    page_id: Uuid,
    title: String,
    icon: Option<String>,
    thread_id: Uuid,
    reader: i16,
    #[sqlx(flatten)]
    said: SaidRow,
}

/// A notification before anybody in its comment is named.
struct Told {
    id: NotificationId,
    kind: NotificationKind,
    state: NotificationState,
    at: OffsetDateTime,
    page: NotifiedPage,
    thread: ThreadId,
    reader: AccessLevel,
    said: Stored,
}

impl Row {
    fn read(self) -> Result<Told, DbError> {
        Ok(Told {
            id: NotificationId(self.notification_id),
            kind: decode(self.kind.as_str())?,
            state: match self.read_at {
                None => NotificationState::Unread,
                Some(_) => NotificationState::Read,
            },
            at: self.at,
            page: NotifiedPage {
                page_id: PageId(self.page_id),
                title: decode(self.title)?,
                icon: self.icon.map(decode).transpose()?,
            },
            thread: ThreadId(self.thread_id),
            reader: decode(self.reader)?,
            said: self.said.read()?,
        })
    }
}

/// Whether to ask for the unread ones, the read ones, or all.
fn is_unread(state: Option<NotificationState>) -> Option<bool> {
    state.map(|state| match state {
        NotificationState::Unread => true,
        NotificationState::Read => false,
    })
}

/// How many unread notifications the reader of `inbox` has, which is a statement made of [`COUNT`]. This is
/// the one function that counts, for a workspace and for all of them.
pub(super) async fn counted(
    conn: impl PgExecutor<'_>,
    inbox: QueryAs<'static, Postgres, (i64,), PgArguments>,
) -> Result<Unread, DbError> {
    let inbox = inbox
        .bind(TO_READ_COMMENTS.as_i16())
        .bind(i64::from(Unread::LOOKED_FOR));
    let (found,) = inbox.fetch_one(conn).await?;
    Ok(Unread::counted(decode(found)?))
}

/// The statement that counts for the caller, as far as they reach.
pub(super) fn count_for(scope: &Scope) -> QueryAs<'static, Postgres, (i64,), PgArguments> {
    as_reader(COUNT, scope)
}

impl Db {
    /// What the caller was told in the workspace, newest first: the first 50, or those before `before`, in
    /// one state or in any. Only of pages that they can open now and that are not in the trash, and for a
    /// program for one space only of pages there. Each comment is as it is now, and its people and pages are
    /// named as for a thread.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn notifications(
        &self,
        scope: &Scope,
        state: Option<NotificationState>,
        before: Option<NotificationId>,
    ) -> Result<NotificationList, DbError> {
        let most = NotificationList::PART;
        let more: i64 = decode(most + 1)?;
        let rows = as_reader::<Row>(LIST, scope)
            .bind(TO_READ_COMMENTS.as_i16())
            .bind(before.map(|before| before.0))
            .bind(is_unread(state))
            .bind(more);
        let rows = rows.fetch_all(&self.pool).await?;
        let mut told = rows
            .into_iter()
            .map(Row::read)
            .collect::<Result<Vec<_>, _>>()?;
        let next = if told.len() > most {
            told.truncate(most);
            told.last().map(|last| last.id)
        } else {
            None
        };
        let mut named = CommentNames::default();
        told.iter().for_each(|told| told.said.name_into(&mut named));
        let names = self.names(scope, &named.pages, &named.people).await?;
        let notifications = told.into_iter().map(|told| {
            let comment = told.said.comment(&names, told.reader);
            let thread_id = told.thread;
            let about = match told.kind {
                NotificationKind::CommentMention => {
                    NotificationAbout::CommentMention { thread_id, comment }
                }
                NotificationKind::Reply => NotificationAbout::Reply { thread_id, comment },
                NotificationKind::PageComment => {
                    NotificationAbout::PageComment { thread_id, comment }
                }
                NotificationKind::PageMention => return Err(not_of_a_comment()),
            };
            Ok(Notification {
                id: told.id,
                state: told.state,
                at: told.at.into(),
                page: told.page,
                about,
            })
        });
        Ok(NotificationList {
            notifications: notifications.collect::<Result<_, _>>()?,
            next,
            named: shown(&names),
        })
    }

    /// How many notifications the caller has not read in the workspace, of those that [`Db::notifications`]
    /// would list.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn unread(&self, scope: &Scope) -> Result<Unread, DbError> {
        counted(&self.pool, count_for(scope)).await
    }

    /// The workspaces of a person in which something is unread, each with how much, by the id of the
    /// workspace. It counts as [`Db::unread`] does, for each workspace by itself: what can be read is decided
    /// there.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn unread_everywhere(
        &self,
        person: &SessionPrincipal,
    ) -> Result<Vec<UnreadWorkspace>, DbError> {
        /// How many workspaces are counted at a time, so that one request takes few connections.
        const TOGETHER: usize = 4;
        let user = person.user_id();
        let workspaces: Vec<Uuid> = sqlx::query_scalar(
            "SELECT m.workspace_id FROM memberships m
               JOIN workspaces w ON w.id = m.workspace_id AND w.deleted_at IS NULL
              WHERE m.user_id = $1 ORDER BY m.workspace_id",
        )
        .bind(user.0)
        .fetch_all(&self.pool)
        .await?;
        let mut unread = Vec::new();
        for some in workspaces.chunks(TOGETHER) {
            let counts = some.iter().map(|workspace| async move {
                let workspace_id = WorkspaceId(*workspace);
                // A person at a browser: nothing holds them below what their role and the lists give.
                let inbox = as_person(COUNT, workspace_id, user, AccessLevel::Full);
                let unread = counted(&self.pool, inbox).await?;
                Ok::<_, DbError>(UnreadWorkspace {
                    workspace_id,
                    unread,
                })
            });
            unread.extend(try_join_all(counts).await?);
        }
        unread.retain(|workspace| !workspace.unread.is_nothing());
        Ok(unread)
    }
}

/// `inbox_cte!` has only what is about a comment.
fn not_of_a_comment() -> DbError {
    DbError::Internal(anyhow::anyhow!(
        "a notification about a comment is of a kind that has none"
    ))
}
