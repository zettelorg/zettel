//! How much of a connection an account and a workspace have used on a day, and whether they may use more.
//!
//! A connection has two limits for a day of UTC: for one member of a workspace, and for all of the workspace.
//! What counts is what the provider says it read anew and wrote: `counted`. Before a call nobody knows that
//! number, so the call takes what it is about to send and [`FOR_THE_ANSWER`] beforehand ([`reserve`]), under the
//! lock of the workspace, and only if neither sum passes its limit with it ([`refused`]). Afterwards the number
//! is put right ([`Db::settle_ai_usage`]). So no call is let through that does not fit into the day as it is
//! counted then, twenty questions at once take no more than one after the other, and a server that stops in
//! between has counted too much, never too little.
//!
//! The numbers belong to the account and the workspace, not to the membership: whoever leaves a workspace and
//! comes back has the day that they had, and so has the workspace. A row goes after 400 days (`cleanup.rs`),
//! or with its workspace or its account.

use sqlx::PgConnection;
use sqlx::types::time::{Date, OffsetDateTime};
use zettel_api::{AiConnectionId, Timestamp, UserId, WorkspaceId};

use super::asking::MaySend;
use crate::{Db, DbError};

/// What a call counts for beside what it sends, until the provider has said what the answer was.
pub const FOR_THE_ANSWER: u32 = 4_000;

/// What a provider says a call took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tokens {
    /// What it read anew: not from what it had kept of an earlier call.
    pub input: u32,
    /// What it read of that. It costs a tenth or nothing, and does not count for the limits.
    pub cached: u32,
    pub output: u32,
}

impl Tokens {
    /// What the limits look at.
    #[must_use]
    pub fn counted(self) -> u64 {
        u64::from(self.input) + u64::from(self.output)
    }

    /// Both together. A number that is too large stays the largest.
    #[must_use]
    pub fn and(self, more: Self) -> Self {
        Self {
            input: self.input.saturating_add(more.input),
            cached: self.cached.saturating_add(more.cached),
            output: self.output.saturating_add(more.output),
        }
    }
}

/// One of the two limits that a connection has for a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// What one member of a workspace may use.
    Person,
    /// What everybody in a workspace may use together.
    Workspace,
}

impl Limit {
    /// Whose it is, for the log.
    #[must_use]
    pub const fn whose(self) -> &'static str {
        match self {
            Self::Person => "a member",
            Self::Workspace => "a workspace",
        }
    }
}

/// Why something does not fit into a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoRoom {
    /// With it, more would be counted today than this limit allows. Tomorrow it may fit.
    Today { limit: Limit, resets_at: Timestamp },
    /// It is more than this limit allows in a whole day, so no day has room for it.
    Never { limit: Limit },
}

/// What is counted today, and what may be.
#[derive(sqlx::FromRow)]
struct Day {
    person_limit: i64,
    workspace_limit: i64,
    person: i64,
    workspace: i64,
    day: Date,
    resets_at: OffsetDateTime,
}

/// What `person` and their workspace have used of `connection` today. `None` if the connection is gone.
///
/// Whoever decides by this holds the lock of the workspace, so nobody takes anything meanwhile.
async fn today(
    conn: &mut PgConnection,
    (workspace, person): (WorkspaceId, UserId),
    connection: AiConnectionId,
) -> Result<Option<Day>, DbError> {
    let day = sqlx::query_as(
        "SELECT c.person_daily_tokens AS person_limit, c.workspace_daily_tokens AS workspace_limit,
                coalesce(sum(u.counted) FILTER (WHERE u.user_id = $2), 0)::bigint AS person,
                coalesce(sum(u.counted), 0)::bigint AS workspace,
                today.day, (today.day + 1)::timestamp AT TIME ZONE 'UTC' AS resets_at
           FROM ai_connections c
          CROSS JOIN (SELECT (now() AT TIME ZONE 'UTC')::date AS day) today
           LEFT JOIN ai_usage u
             ON u.workspace_id = $1 AND u.connection_id = c.id AND u.day = today.day
          WHERE c.id = $3
          GROUP BY c.id, today.day",
    )
    .bind(workspace.0)
    .bind(person.0)
    .bind(connection.0);
    Ok(day.fetch_optional(conn).await?)
}

/// Why `taking` tokens more do not fit into `day`, if they do not: the one rule for both limits. What is taken
/// may fill a limit to the last token, and not pass it.
fn refused(day: &Day, taking: i64) -> Option<NoRoom> {
    let limits = [
        (Limit::Person, day.person, day.person_limit),
        (Limit::Workspace, day.workspace, day.workspace_limit),
    ];
    let never = limits.iter().find(|(_, _, most)| taking > *most);
    if let Some((limit, _, _)) = never {
        return Some(NoRoom::Never { limit: *limit });
    }
    let today = limits
        .iter()
        .find(|(_, used, most)| used.saturating_add(taking) > *most);
    today.map(|(limit, _, _)| NoRoom::Today {
        limit: *limit,
        resets_at: day.resets_at.into(),
    })
}

/// Whether `person` may begin a question today: whether one token is left of both limits. `None` if the
/// connection is gone.
pub(super) async fn room(
    conn: &mut PgConnection,
    by: (WorkspaceId, UserId),
    connection: AiConnectionId,
) -> Result<Option<Result<(), NoRoom>>, DbError> {
    let day = today(conn, by, connection).await?;
    Ok(day.map(|day| refused(&day, 1).map_or(Ok(()), Err)))
}

/// The same for one call that is known already: whether `about_to_send` tokens and [`FOR_THE_ANSWER`] fit into the day as
/// it is now. It takes nothing: [`reserve`] asks again.
pub(super) async fn room_for(
    conn: &mut PgConnection,
    by: (WorkspaceId, UserId),
    connection: AiConnectionId,
    about_to_send: u32,
) -> Result<Option<Result<(), NoRoom>>, DbError> {
    let day = today(conn, by, connection).await?;
    let taking = taking_of(about_to_send);
    Ok(day.map(|day| refused(&day, taking).map_or(Ok(()), Err)))
}

fn taking_of(about_to_send: u32) -> i64 {
    i64::from(about_to_send) + i64::from(FOR_THE_ANSWER)
}

/// What one call to a provider has taken beforehand. [`Db::settle_ai_usage`] takes it back for what the call
/// used. One that nobody settles stays counted.
#[derive(Debug)]
pub(super) struct Reservation {
    workspace: WorkspaceId,
    person: UserId,
    connection: AiConnectionId,
    day: Date,
    counted: i64,
}

/// Takes `about_to_send` tokens and [`FOR_THE_ANSWER`] of today for a call by `person`, if both limits have
/// room for that. `None` if the connection is gone.
pub(super) async fn reserve(
    conn: &mut PgConnection,
    (workspace, person): (WorkspaceId, UserId),
    connection: AiConnectionId,
    about_to_send: u32,
) -> Result<Option<Result<Reservation, NoRoom>>, DbError> {
    let Some(day) = today(conn, (workspace, person), connection).await? else {
        return Ok(None);
    };
    let counted = taking_of(about_to_send);
    if let Some(no_room) = refused(&day, counted) {
        return Ok(Some(Err(no_room)));
    }
    sqlx::query(
        "INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (workspace_id, user_id, connection_id, day)
         DO UPDATE SET counted = ai_usage.counted + EXCLUDED.counted",
    )
    .bind(workspace.0)
    .bind(person.0)
    .bind(connection.0)
    .bind(day.day)
    .bind(counted)
    .execute(conn)
    .await?;
    Ok(Some(Ok(Reservation {
        workspace,
        person,
        connection,
        day: day.day,
        counted,
    })))
}

impl Db {
    /// Puts what the call of `sent` has taken beforehand right, now that the provider has said what it used:
    /// nothing, if the call never got an answer. It takes the go-ahead, so a call is settled once.
    ///
    /// The server does this after a call, for whoever asked. It decides nothing, so it takes no lock.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn settle_ai_usage(&self, sent: MaySend, used: Tokens) -> Result<(), DbError> {
        let reserved = sent.reserved;
        let counted = i64::try_from(used.counted()).unwrap_or(i64::MAX);
        if used == Tokens::default() {
            // A day with nothing else in it has no row, as before the call. If there is more in it by now, it stays.
            let gone = sqlx::query(
                "DELETE FROM ai_usage
                  WHERE workspace_id = $1 AND user_id = $2 AND connection_id = $3 AND day = $4
                    AND counted = $5 AND input_tokens = 0 AND cached_tokens = 0 AND output_tokens = 0",
            )
            .bind(reserved.workspace.0)
            .bind(reserved.person.0)
            .bind(reserved.connection.0)
            .bind(reserved.day)
            .bind(reserved.counted)
            .execute(&self.pool)
            .await?;
            if gone.rows_affected() > 0 {
                return Ok(());
            }
        }
        sqlx::query(
            "UPDATE ai_usage
                SET counted = greatest(0, counted - $5 + $6), input_tokens = input_tokens + $7,
                    cached_tokens = cached_tokens + $8, output_tokens = output_tokens + $9
              WHERE workspace_id = $1 AND user_id = $2 AND connection_id = $3 AND day = $4",
        )
        .bind(reserved.workspace.0)
        .bind(reserved.person.0)
        .bind(reserved.connection.0)
        .bind(reserved.day)
        .bind(reserved.counted)
        .bind(counted)
        .bind(i64::from(used.input))
        .bind(i64::from(used.cached))
        .bind(i64::from(used.output))
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(person: i64, workspace: i64) -> Day {
        Day {
            person_limit: 10_000,
            workspace_limit: 12_000,
            person,
            workspace,
            day: Date::MIN,
            resets_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn limit_of(no_room: Option<NoRoom>) -> Option<(Limit, bool)> {
        no_room.map(|no_room| match no_room {
            NoRoom::Today { limit, .. } => (limit, true),
            NoRoom::Never { limit } => (limit, false),
        })
    }

    #[test]
    fn a_limit_may_be_filled_and_not_passed() {
        assert_eq!(refused(&day(0, 0), 10_000), None);
        assert_eq!(refused(&day(4_000, 4_000), 6_000), None);
        let person = Some((Limit::Person, true));
        assert_eq!(limit_of(refused(&day(4_000, 4_000), 6_001)), person);
        assert_eq!(limit_of(refused(&day(10_000, 10_000), 1)), person);
        // The workspace has used more than this person: others were asking as well.
        let workspace = Some((Limit::Workspace, true));
        assert_eq!(limit_of(refused(&day(0, 11_000), 1_001)), workspace);
        assert_eq!(refused(&day(0, 11_000), 1_000), None);
        // More than a whole day has, however little is used.
        assert_eq!(
            limit_of(refused(&day(0, 0), 10_001)),
            Some((Limit::Person, false))
        );
    }

    #[test]
    fn what_is_read_from_the_cache_does_not_count() {
        let call = Tokens {
            input: 1200,
            cached: 90_000,
            output: 300,
        };
        assert_eq!(call.counted(), 1500);
        let twice = call.and(call);
        assert_eq!(
            (twice.input, twice.cached, twice.output),
            (2400, 180_000, 600)
        );
        let most = Tokens {
            input: u32::MAX,
            ..call
        };
        assert_eq!(most.and(call).input, u32::MAX);
        assert_eq!(most.and(most).counted(), u64::from(u32::MAX) + 600);
    }
}
