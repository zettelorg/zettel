//! The inbox of one person in a workspace, and how much of it they have not read.

use futures_util::future::try_join_all;
use sqlx::postgres::{PgArguments, PgExecutor, PgRow};
use sqlx::query::QueryAs;
use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, Postgres, Row as _};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, BlockId, CommentNames, Notification, NotificationAbout, NotificationId,
    NotificationKind, NotificationList, NotificationState, NotifiedPage, PageId, PartOf, ThreadId,
    Unread, UnreadWorkspace, UserId, WorkspaceId,
};
use zettel_doc::markdown::Names;

use crate::access::{as_person, as_reader};
use crate::codec::decode;
use crate::comments::{SaidRow, Stored, TO_READ_COMMENTS, author, shown};
use crate::editor::How;
use crate::tree::part;
use crate::{Db, DbError, Scope, SessionPrincipal};

/// Whether the notification `n` is an entry of the inbox. **What one writer has mentioned somebody for on one page is one
/// entry**, as far as it is unread, and one as far as it is read: a list of tasks can name one person thirty times. The
/// entry is the newest of those whose mention still stands, so whatever is taken out of the text takes nothing else with
/// it. Each is told and stored for itself, and only whoever lists or counts them asks this.
macro_rules! is_entry {
    () => {
        "NOT EXISTS (
           SELECT 1 FROM notifications later
             JOIN page_mentions still ON still.workspace_id = $1 AND still.page_id = later.page_id
                                     AND still.mention_id = later.mention_id AND still.stands
            WHERE n.mention_id IS NOT NULL AND later.mention_id IS NOT NULL
              AND later.workspace_id = $1 AND later.user_id = $2 AND later.page_id = n.page_id
              AND later.actor_id = n.actor_id AND later.id > n.id
              AND (later.read_at IS NULL) = (n.read_at IS NULL))"
    };
}

/// Whether the notification `n` is the one that is named with `$6`, or one of those that this entry stands for: see
/// [`is_entry`]. One that came after it is none of them.
macro_rules! of_entry {
    () => {
        "n.id <= $6 AND (n.id = $6 OR n.mention_id IS NOT NULL AND EXISTS (
           SELECT 1 FROM notifications entry
            WHERE entry.workspace_id = $1 AND entry.user_id = $2 AND entry.id = $6
              AND entry.mention_id IS NOT NULL AND entry.page_id = n.page_id AND entry.actor_id = n.actor_id))"
    };
}
pub(super) use of_entry;

/// `inbox`: what the caller of [`as_reader`] was told in the workspace `$1`, each with its page as it is called
/// now and with its comment or its mention, of the pages that are not in the trash and on which they have the level `$5`,
/// which is [`TO_READ_COMMENTS`]: that of whoever can open the page. A statement goes on after it with `SELECT`, with
/// values from `$6`.
///
/// `$which` is what follows the `WHERE` of their notifications `n`, up to an `ORDER BY`. These are found first, and then
/// what each is about, one by one: the two `OFFSET 0` keep Postgres to that, and a `LIMIT` ends it. Otherwise it reads
/// every thread of the workspace for the newest fifty.
///
/// This is the one way to the notifications of a person: the list, the count and whoever marks one begin with
/// it. Its comments come by `readable_comments!`, which is what lets anybody at a comment, so nothing is shown
/// or counted of a page that the caller cannot open at this moment, whatever they could do when the row was
/// written. A mention in the text of a page is there as long as it stands in the text (`mentions.rs`), and has the
/// columns of a comment: who wrote it, and through what. Its `mention_id` says that it is one.
macro_rules! inbox_cte {
    ($which:expr) => {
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
            ", NULL::text AS mention_id
                     FROM ",
            $crate::comments::readable_comments!("$5"),
            "
                    WHERE p.workspace_id = $1 AND p.id = n.page_id AND p.trashed_at IS NULL
                      AND t.id = n.thread_id AND c.id = n.comment_id
                   UNION ALL
                   SELECT p.id, p.title, p.icon, NULL::uuid, ",
            $crate::access::readable_level!("p.access_list_id"),
            ", NULL::uuid, m.author_id, m.via, m.token_name, NULL::text, n.created_at, NULL::timestamptz, m.mention_id
                     FROM pages p
                     JOIN page_mentions m ON m.workspace_id = $1 AND m.page_id = p.id AND ",
            $crate::access::has_level!("p.access_list_id", "$5"),
            "
                    WHERE p.workspace_id = $1 AND p.id = n.page_id AND p.trashed_at IS NULL
                      AND m.mention_id = n.mention_id AND m.stands OFFSET 0
                 ) about
             )"
        )
    };
}
pub(super) use inbox_cte;

/// One part of the inbox, newest first: what is older than `$6`, in the state `$7` or
/// in any, and at most `$8`.
const LIST: &str = concat!(
    inbox_cte!(concat!(
        "n.id < $6 AND ($7::bool IS NULL OR (n.read_at IS NULL) = $7) AND ",
        is_entry!(),
        " ORDER BY n.id DESC"
    )),
    " SELECT * FROM inbox ORDER BY notification_id DESC LIMIT $8"
);

/// How many of the inbox are unread, of at most `$6`.
const COUNT: &str = concat!(
    inbox_cte!(concat!("n.read_at IS NULL AND ", is_entry!())),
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
    reader: i16,
    #[sqlx(flatten)]
    about: AboutRow,
}

/// What a row of the inbox is about.
enum AboutRow {
    Comment { thread: Uuid, said: SaidRow },
    Mention(MentionRow),
}

/// A mention in the text of a page.
#[derive(FromRow)]
struct MentionRow {
    mention_id: String,
    author_id: Uuid,
    via: Option<String>,
    token_name: Option<String>,
}

impl<'r> FromRow<'r, PgRow> for AboutRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        if row.try_get::<Option<&str>, _>("mention_id")?.is_some() {
            return Ok(Self::Mention(MentionRow::from_row(row)?));
        }
        Ok(Self::Comment {
            thread: row.try_get("thread_id")?,
            said: SaidRow::from_row(row)?,
        })
    }
}

/// What a notification is about, before anybody in it is named.
enum About {
    Comment { thread: ThreadId, said: Stored },
    Mention { id: BlockId, by: UserId, how: How },
}

/// A notification before anybody in it is named.
struct Told {
    id: NotificationId,
    kind: NotificationKind,
    state: NotificationState,
    at: OffsetDateTime,
    page: NotifiedPage,
    reader: AccessLevel,
    about: About,
}

impl AboutRow {
    fn read(self) -> Result<About, DbError> {
        Ok(match self {
            Self::Comment { thread, said } => About::Comment {
                thread: ThreadId(thread),
                said: said.read()?,
            },
            Self::Mention(MentionRow {
                mention_id,
                author_id,
                via,
                token_name,
            }) => About::Mention {
                id: decode(mention_id)?,
                by: UserId(author_id),
                how: How::read(via, token_name)?,
            },
        })
    }
}

impl About {
    /// Adds everybody and every page that it names.
    fn name_into(&self, all: &mut CommentNames) {
        match self {
            Self::Comment { said, .. } => said.name_into(all),
            Self::Mention { by, .. } => {
                all.people.insert(*by);
            }
        }
    }

    /// For a reader who may do `reader` on the page.
    fn told(
        self,
        kind: NotificationKind,
        names: &Names,
        reader: AccessLevel,
    ) -> Result<NotificationAbout, DbError> {
        match (kind, self) {
            (NotificationKind::PageMention, Self::Mention { id, by, how }) => {
                Ok(NotificationAbout::PageMention {
                    mention_id: id,
                    by: author(names, by, how, reader),
                })
            }
            (NotificationKind::CommentMention, Self::Comment { thread, said }) => {
                Ok(NotificationAbout::CommentMention {
                    thread_id: thread,
                    comment: said.comment(names, reader),
                })
            }
            (NotificationKind::Reply, Self::Comment { thread, said }) => {
                Ok(NotificationAbout::Reply {
                    thread_id: thread,
                    comment: said.comment(names, reader),
                })
            }
            (NotificationKind::PageComment, Self::Comment { thread, said }) => {
                Ok(NotificationAbout::PageComment {
                    thread_id: thread,
                    comment: said.comment(names, reader),
                })
            }
            (NotificationKind::PageMention, Self::Comment { .. })
            | (
                NotificationKind::CommentMention
                | NotificationKind::Reply
                | NotificationKind::PageComment,
                Self::Mention { .. },
            ) => Err(of_another_kind()),
        }
    }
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
            reader: decode(self.reader)?,
            about: self.about.read()?,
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
    /// What the caller was told in the workspace, newest first: a part of it, in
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
        wanted: PartOf<NotificationList>,
    ) -> Result<NotificationList, DbError> {
        let rows = as_reader::<Row>(LIST, scope)
            .bind(TO_READ_COMMENTS.as_i16())
            .bind(part::before(wanted.after.map(|last| last.0)))
            .bind(is_unread(state))
            .bind(part::limit(wanted.limit));
        let rows = rows.fetch_all(&self.pool).await?;
        let told = rows
            .into_iter()
            .map(Row::read)
            .collect::<Result<Vec<_>, _>>()?;
        let (told, next) = part::cut(told, wanted.limit, |told| told.id);
        let mut named = CommentNames::default();
        told.iter()
            .for_each(|told| told.about.name_into(&mut named));
        let names = self.names(scope, &named.pages, &named.people).await?;
        let items = told.into_iter().map(|told| {
            let about = told.about.told(told.kind, &names, told.reader)?;
            Ok::<_, DbError>(Notification {
                id: told.id,
                state: told.state,
                at: told.at.into(),
                page: told.page,
                about,
            })
        });
        Ok(NotificationList {
            named: shown(&names),
            items: items.collect::<Result<_, _>>()?,
            next,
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

/// The checks of the table hold it.
fn of_another_kind() -> DbError {
    DbError::Internal(anyhow::anyhow!(
        "a notification is of a kind that says something else than what it is about"
    ))
}
