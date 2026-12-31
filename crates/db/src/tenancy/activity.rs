//! What programs change and read with their API tokens, written down for whoever made the token.
//!
//! The line about a change is written before it, so that none can be missing: without a line there is no
//! change. What became of it is added after the answer, and may be missing.

use std::time::Duration;

use sqlx::types::time::{Date, OffsetDateTime};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ApiTokenId, PageId, PageSwap, PageWas, ParentRef, PartOf,
    SeveralPages, SpaceId, Swap, TokenActivity, TokenActivityId, TokenActivityPage, TokenReads,
    UserId, WorkspaceId,
};

mod values;

pub(crate) use values::{NotedValue, note_values};

use super::read_all;
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tree::{part, texts};
use crate::write::{Subject, WorkspaceTx, waits_for_nothing};
use crate::{Db, DbError, Refusal, Scope};

/// `token_activity.outcome` of a change that was made. All others are the code of an error.
const DONE: &str = "done";

/// Writes down that these changes were made, in the transaction that stores them.
pub(crate) async fn mark_done(
    conn: &mut PgConnection,
    workspaces: &[Uuid],
    lines: &[Uuid],
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE token_activity a SET outcome = $3
           FROM unnest($1::uuid[], $2::uuid[]) AS line (workspace_id, id)
          WHERE a.workspace_id = line.workspace_id AND a.id = line.id",
    )
    .bind(workspaces)
    .bind(lines)
    .bind(DONE)
    .execute(conn)
    .await?;
    Ok(())
}

/// What is new comes before what the request named: the line about a copy is about the copy.
const STORE_DONE: &str = "UPDATE token_activity
    SET outcome = $3, subject_id = coalesce($4, subject_id), page_count = $5 WHERE workspace_id = $1 AND id = $2";

/// `subject_id` and `page_count` of what a line is about.
fn columns(about: Option<Subject>) -> Result<(Option<Uuid>, Option<i32>), DbError> {
    let (one, pages) = match about {
        None => (None, None),
        Some(Subject::One(id)) => (Some(id), None),
        Some(Subject::Pages(count)) => (None, Some(count)),
    };
    let pages = pages.map(i32::try_from).transpose();
    let pages = pages.map_err(|error| DbError::Internal(error.into()))?;
    Ok((one, pages))
}

/// How many outcomes wait at most, with everything else that is written after an answer. Those of others
/// stay open.
const ROOM: usize = 1000;

/// How long one of them may take.
const LIMIT: Duration = Duration::from_secs(5);

/// A line about a change that a program has begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityLine {
    pub(crate) workspace: WorkspaceId,
    pub(crate) id: TokenActivityId,
}

/// How much a program has read since that was last stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewReads {
    pub workspace_id: WorkspaceId,
    pub user_id: UserId,
    pub token_id: ApiTokenId,
    pub pages: u32,
    pub searches: u32,
}

#[derive(sqlx::FromRow)]
struct ActivityRow {
    id: Uuid,
    at: OffsetDateTime,
    token_id: Uuid,
    token_name: String,
    via: String,
    operation: String,
    subject_id: Option<Uuid>,
    page_count: Option<i32>,
    old_space: Option<Uuid>,
    old_parent: Option<Uuid>,
    old_title: Option<String>,
    new_title: Option<String>,
    old_icon: Option<String>,
    new_icon: Option<String>,
    old_names: Option<Vec<String>>,
    new_names: Option<Vec<String>>,
    /// Each as `(page, property, was, became)`, the values as JSON.
    values_were: Option<String>,
    outcome: Option<String>,
    attempts: i32,
}

impl TryFrom<ActivityRow> for TokenActivity {
    type Error = DbError;

    fn try_from(row: ActivityRow) -> Result<Self, DbError> {
        let below = row.old_parent.map(|page| ParentRef::Page {
            page_id: PageId(page),
        });
        let on_top = row.old_space.map(|space| ParentRef::Space {
            space_id: SpaceId(space),
        });
        Ok(Self {
            id: TokenActivityId(row.id),
            at: row.at.into(),
            token_id: ApiTokenId(row.token_id),
            token_name: decode(row.token_name)?,
            via: decode(row.via.as_str())?,
            operation: row.operation,
            subject: row.subject_id.map(|id| id.to_string()),
            page_count: row.page_count.map(count).transpose()?,
            moved_from: below.or(on_top),
            was: PageWas::of(PageSwap {
                title: swap((row.old_title, row.new_title), decode)?,
                icon: swap((row.old_icon, row.new_icon), decode)?,
                other_names: swap((row.old_names, row.new_names), |names| {
                    names.into_iter().map(decode).collect()
                })?,
            }),
            values_were: row.values_were.as_deref().map(values::read).transpose()?,
            attempts: count(row.attempts)?,
            outcome: match row.outcome.as_deref() {
                None => ActivityOutcome::Unknown,
                Some(DONE) => ActivityOutcome::Done,
                Some(code) => ActivityOutcome::Refused {
                    code: decode(code)?,
                },
            },
        })
    }
}

/// What a change replaced, and by what. A check of the table keeps the two together.
fn swap<Stored, T: PartialEq>(
    (was, became): (Option<Stored>, Option<Stored>),
    read: impl Fn(Stored) -> Result<T, DbError>,
) -> Result<Option<Swap<T>>, DbError> {
    match was.zip(became) {
        Some((was, became)) => Ok(Swap::between(read(was)?, read(became)?)),
        None => Ok(None),
    }
}

/// A count as it is stored, which the table keeps from being negative.
fn count(stored: i32) -> Result<u32, DbError> {
    u32::try_from(stored).map_err(|error| DbError::Internal(anyhow::Error::from(error)))
}

#[derive(sqlx::FromRow)]
struct ReadsRow {
    token_id: Uuid,
    token_name: String,
    day: Date,
    pages: i32,
    searches: i32,
}

impl TryFrom<ReadsRow> for TokenReads {
    type Error = DbError;

    fn try_from(row: ReadsRow) -> Result<Self, DbError> {
        Ok(Self {
            token_id: ApiTokenId(row.token_id),
            token_name: decode(row.token_name)?,
            day: row.day.into(),
            pages: count(row.pages)?,
            searches: count(row.searches)?,
        })
    }
}

impl Db {
    /// Writes down that a program is about to do `operation` to `subject`, and gives back its scope with
    /// that line. Somebody at a browser gets none.
    ///
    /// `line` is new for each thing that a program does, and the same one for each try of it: the second try goes on
    /// with the line of the first.
    ///
    /// # Errors
    ///
    /// `unauthenticated` if the token has ended meanwhile. Otherwise fails if the line cannot be written.
    /// The program must not get any further then.
    pub async fn begin_activity(
        &self,
        scope: Scope,
        line: TokenActivityId,
        operation: &str,
        subject: Option<Uuid>,
    ) -> Result<Scope, DbError> {
        let (via, Some(token)) = scope.via() else {
            return Ok(scope);
        };
        let line = ActivityLine {
            workspace: scope.workspace_id(),
            id: line,
        };
        // The change waits for the line, if it is made.
        let is_theirs: bool = sqlx::query_scalar(concat!(
            "WITH token AS (
               SELECT workspace_id, id, user_id, name FROM api_tokens
                WHERE workspace_id = $1 AND id = $2 AND ",
            waits_for_nothing!(),
            "), line AS (
               INSERT INTO token_activity
                   (workspace_id, id, user_id, token_id, token_name, via, operation, subject_id)
               SELECT t.workspace_id, $3, t.user_id, t.id, t.name, $4, $5, $6 FROM token t
               ON CONFLICT (workspace_id, id) DO NOTHING
             ) SELECT EXISTS (SELECT 1 FROM token)",
        ))
        .bind(line.workspace.0)
        .bind(token.0)
        .bind(line.id.0)
        .bind(via)
        .bind(operation)
        .bind(subject)
        .fetch_one(&self.pool)
        .await?;
        if !is_theirs {
            return Err(Refusal::SIGN_IN_FIRST.into());
        }
        Ok(scope.with_activity(line))
    }

    /// Adds to the line of a program which pages it is about to change, where the address of the change does not say it.
    /// Somebody at a browser has no line.
    ///
    /// A line that says it already stays as it is. So another try of the same call does not wait here for one that is at
    /// work, and holds no connection for that.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written. The program must not get any further then.
    pub async fn name_activity(&self, scope: &Scope, pages: &SeveralPages) -> Result<(), DbError> {
        let Some(line) = scope.activity() else {
            return Ok(());
        };
        let (one, count) = columns(Some(pages.into()))?;
        sqlx::query(concat!(
            "UPDATE token_activity SET subject_id = $3, page_count = $4
              WHERE workspace_id = $1 AND id = $2 AND subject_id IS NULL AND page_count IS NULL AND ",
            waits_for_nothing!(),
        ))
        .bind(line.workspace.0)
        .bind(line.id.0)
        .bind(one)
        .bind(count)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Writes down what became of it, and returns at once. If it cannot be written, the line stays open. A
    /// change that was made has said so itself, and that stays: see `note_done`.
    pub fn end_activity(&self, line: ActivityLine, outcome: Result<(), ApiErrorCode>) {
        let word = match outcome {
            Ok(()) => DONE,
            Err(code) => code.as_str(),
        };
        self.write_later(store_outcome(self.pool.clone(), line, word));
    }

    /// Writes down that a program tried `operation` and was not let in for it, and returns at once: nothing
    /// was changed, so nothing waits for the line. Somebody at a browser gets none. The refusals of one hour
    /// that are alike are one line, so a program that tries again and again adds to a number.
    ///
    /// `subject` is what the program named. It is told to nobody but the owner of the token, as an id, and
    /// nothing was looked up for it.
    pub fn count_refusal(
        &self,
        scope: &Scope,
        operation: &str,
        subject: Option<Uuid>,
        code: ApiErrorCode,
    ) {
        /// One line for all refusals of a token, a way in, an operation and a reason within an hour. It names what
        /// they were about only as long as that was always the same thing.
        const COUNT_REFUSAL: &str = concat!(
            "INSERT INTO token_activity AS a
       (workspace_id, id, user_id, token_id, token_name, via, operation, subject_id, outcome, refused_in)
            SELECT t.workspace_id, $3, t.user_id, t.id, t.name, $4, $5, $6, $7, date_trunc('hour', now(), 'UTC')
              FROM api_tokens t WHERE t.workspace_id = $1 AND t.id = $2 AND ",
            waits_for_nothing!(),
            "
            ON CONFLICT (workspace_id, token_id, via, operation, outcome, refused_in) WHERE refused_in IS NOT NULL
            DO UPDATE SET attempts = least(a.attempts::bigint + 1, 2147483647),
                          subject_id = CASE WHEN a.subject_id IS NOT DISTINCT FROM EXCLUDED.subject_id
                                    THEN a.subject_id END"
        );
        let (via, Some(token)) = scope.via() else {
            return;
        };
        let (pool, workspace, operation) = (
            self.pool.clone(),
            scope.workspace_id(),
            operation.to_owned(),
        );
        self.write_later(async move {
            sqlx::query(COUNT_REFUSAL)
                .bind(workspace.0)
                .bind(token.0)
                .bind(TokenActivityId::generate().0)
                .bind(via)
                .bind(operation)
                .bind(subject)
                .bind(code.as_str())
                .execute(&pool)
                .await?;
            Ok(())
        });
    }

    /// Takes a line back, for a change that was made before, and returns at once. If this is the line of that change,
    /// which says so, it stays.
    pub fn forget_activity(&self, line: ActivityLine) {
        let pool = self.pool.clone();
        self.write_later(async move {
            sqlx::query(concat!(
                "DELETE FROM token_activity
                  WHERE workspace_id = $1 AND id = $2 AND outcome IS DISTINCT FROM $3 AND ",
                waits_for_nothing!(),
            ))
            .bind(line.workspace.0)
            .bind(line.id.0)
            .bind(DONE)
            .execute(&pool)
            .await?;
            Ok(())
        });
    }

    /// For what is written after an answer. It has a time limit, and is given up if too much waits.
    fn write_later(&self, write: impl Future<Output = Result<(), DbError>> + Send + 'static) {
        if self.commits.len() >= ROOM {
            tracing::warn!("what became of some changes by programs is not written down");
            return;
        }
        self.commits.spawn(async move {
            let failure = match tokio::time::timeout(LIMIT, write).await {
                Ok(Ok(())) => return,
                Ok(Err(error)) => anyhow::Error::from(error),
                Err(elapsed) => elapsed.into(),
            };
            tracing::warn!(error = ?failure, "what became of a change by a program is not written down");
        });
    }

    /// A part of what programs changed with the caller's own tokens in this workspace, newest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn token_activity(
        &self,
        scope: &Scope,
        wanted: PartOf<TokenActivityPage>,
    ) -> Result<TokenActivityPage, DbError> {
        // The page may have been below one that its owner could not see even then. And what a page was called is for
        // whoever can open it, also after the token had it.
        let rows = as_reader::<ActivityRow>(
            concat!(
                readable_cte!(),
                "SELECT a.id, a.at, a.token_id, a.token_name, a.via, a.operation, a.subject_id, a.page_count,
                        a.outcome, a.attempts,
                        (SELECT json_agg(json_build_array(v.page_id, v.property_id, v.was, v.became))::text
                           FROM token_activity_values v
                           JOIN properties t ON t.workspace_id = $1 AND t.id = v.property_id AND t.deleted_at IS NULL
                           JOIN pages p ON p.workspace_id = $1 AND p.id = v.page_id
                          WHERE v.workspace_id = $1 AND v.activity_id = a.id
                            AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE) AS values_were,
                        (SELECT l.space_id FROM access_lists l
                          WHERE a.was_parent_id IS NULL AND l.workspace_id = $1
                            AND l.space_id = a.was_space_id AND l.page_id IS NULL
                            AND l.id IN (SELECT id FROM readable)) AS old_space,
                        (SELECT p.id FROM pages p
                          WHERE p.workspace_id = $1 AND p.id = a.was_parent_id
                            AND p.access_list_id IN (SELECT id FROM readable)) AS old_parent,
                        CASE WHEN changed.is_shown THEN a.was_title END AS old_title,
                        CASE WHEN changed.is_shown THEN a.became_title END AS new_title,
                        CASE WHEN changed.is_shown THEN a.was_icon END AS old_icon,
                        CASE WHEN changed.is_shown THEN a.became_icon END AS new_icon,
                        CASE WHEN changed.is_shown THEN a.was_other_names END AS old_names,
                        CASE WHEN changed.is_shown THEN a.became_other_names END AS new_names
                   FROM token_activity a
                   LEFT JOIN LATERAL (
                     SELECT p.access_list_id IN (SELECT id FROM readable) AS is_shown FROM pages p
                      WHERE p.workspace_id = $1 AND p.id = a.subject_id
                   ) changed ON TRUE
                  WHERE a.workspace_id = $1 AND a.user_id = $2 AND a.id < $5
                  ORDER BY a.id DESC LIMIT $6"
            ),
            scope,
        )
        .bind(part::before(wanted.after.map(|entry| entry.0)))
        .bind(part::limit(wanted.limit))
        .fetch_all(&self.pool)
        .await?;
        let (rows, next) = part::cut(rows, wanted.limit, |row| TokenActivityId(row.id));
        let items = read_all(rows)?;
        Ok(TokenActivityPage { items, next })
    }

    /// Adds to what each token has read today. All of it is stored, or nothing. A token that has ended
    /// since then is left out.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn add_token_reads(&self, new: &[NewReads]) -> Result<(), DbError> {
        let column = |of: fn(&NewReads) -> Uuid| new.iter().map(of).collect::<Vec<_>>();
        let count =
            |of: fn(&NewReads) -> u32| new.iter().map(|it| i64::from(of(it))).collect::<Vec<_>>();
        sqlx::query(concat!(
            "INSERT INTO token_reads AS r
                (workspace_id, token_id, day, user_id, token_name, pages, searches)
             SELECT t.workspace_id, t.id, (now() AT TIME ZONE 'UTC')::date, t.user_id, t.name,
                    least(n.pages, 2147483647), least(n.searches, 2147483647)
               FROM unnest($1::uuid[], $2::uuid[], $3::uuid[], $4::bigint[], $5::bigint[])
                      AS n (workspace_id, token_id, user_id, pages, searches)
               JOIN api_tokens t ON t.workspace_id = n.workspace_id AND t.id = n.token_id
                                AND t.user_id = n.user_id
              WHERE ",
            waits_for_nothing!(),
            "
              ORDER BY t.workspace_id, t.id
             ON CONFLICT (workspace_id, token_id, day) DO UPDATE
                SET token_name = EXCLUDED.token_name,
                    pages = least(r.pages::bigint + EXCLUDED.pages, 2147483647),
                    searches = least(r.searches::bigint + EXCLUDED.searches, 2147483647)",
        ))
        .bind(column(|it| it.workspace_id.0))
        .bind(column(|it| it.token_id.0))
        .bind(column(|it| it.user_id.0))
        .bind(count(|it| it.pages))
        .bind(count(|it| it.searches))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// How much the caller's own tokens read in this workspace, by day, the latest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn token_reads(&self, scope: &Scope) -> Result<Vec<TokenReads>, DbError> {
        let rows: Vec<ReadsRow> = sqlx::query_as(
            "SELECT token_id, token_name, day, pages, searches FROM token_reads
              WHERE workspace_id = $1 AND user_id = $2 ORDER BY day DESC, token_name, token_id",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .fetch_all(&self.pool)
        .await?;
        read_all(rows)
    }
}

/// Not where it says [`DONE`] already. That a change was made is stored with it, and stays whatever the answer was, or
/// whatever became of another try of the same call: they share a line, and what is written after an answer comes in no
/// order.
async fn store_outcome(
    pool: PgPool,
    line: ActivityLine,
    word: &'static str,
) -> Result<(), DbError> {
    sqlx::query(concat!(
        "UPDATE token_activity SET outcome = $3
          WHERE workspace_id = $1 AND id = $2 AND outcome IS DISTINCT FROM $4 AND ",
        waits_for_nothing!(),
    ))
    .bind(line.workspace.0)
    .bind(line.id.0)
    .bind(word)
    .bind(DONE)
    .execute(&pool)
    .await?;
    Ok(())
}

/// Writes down that a change was made, in the transaction that makes it: so the line says so exactly if it is
/// true, also if the program has left meanwhile and nobody hears of it. `about` is what is new, or what the address of the
/// change does not say.
pub(crate) async fn note_done(tx: &mut WorkspaceTx, about: Option<Subject>) -> Result<(), DbError> {
    let Some(line) = tx.scope().activity() else {
        return Ok(());
    };
    let (one, pages) = columns(about)?;
    sqlx::query(STORE_DONE)
        .bind(line.workspace.0)
        .bind(line.id.0)
        .bind(DONE)
        .bind(one)
        .bind(pages)
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Adds to the line about a move where the page was, in the transaction that moves it. Nothing else knows
/// that afterwards.
pub(crate) async fn note_old_place(
    tx: &mut WorkspaceTx,
    space: SpaceId,
    parent: Option<PageId>,
) -> Result<(), DbError> {
    let Some(line) = tx.scope().activity() else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE token_activity SET was_space_id = $3, was_parent_id = $4
          WHERE workspace_id = $1 AND id = $2",
    )
    .bind(line.workspace.0)
    .bind(line.id.0)
    .bind(space.0)
    .bind(parent.map(|page| page.0))
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// The same for what a page was called and its icon, in the transaction that changes them: what the change made another
/// one, if it did, and what it made of it. Without the second nobody could say later whether it is still that.
pub(crate) async fn note_swap(tx: &mut WorkspaceTx, swap: &PageSwap) -> Result<(), DbError> {
    let line = tx.scope().activity();
    let Some(line) = line.filter(|_| *swap != PageSwap::default()) else {
        return Ok(());
    };
    let PageSwap {
        title,
        icon,
        other_names: names,
    } = swap;
    sqlx::query(
        "UPDATE token_activity
            SET was_title = $3, became_title = $4, was_icon = $5, became_icon = $6,
                was_other_names = $7, became_other_names = $8
          WHERE workspace_id = $1 AND id = $2",
    )
    .bind(line.workspace.0)
    .bind(line.id.0)
    .bind(title.as_ref().map(|it| it.was().as_str()))
    .bind(title.as_ref().map(|it| it.became().as_str()))
    .bind(icon.as_ref().map(|it| it.was().as_str()))
    .bind(icon.as_ref().map(|it| it.became().as_str()))
    .bind(names.as_ref().map(|it| texts(it.was())))
    .bind(names.as_ref().map(|it| texts(it.became())))
    .execute(tx.conn())
    .await?;
    Ok(())
}
