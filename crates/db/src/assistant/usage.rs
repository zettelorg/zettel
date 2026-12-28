//! How much of a connection a member and a workspace have used on a day, and whether they may use more.
//!
//! A connection has two limits for a day of UTC: for one member of a workspace, and for all of the workspace.
//! What counts is what the provider says it read anew and wrote: `counted`. Before a call nobody knows that
//! number, so the call takes what it is about to send and [`FOR_THE_ANSWER`] beforehand ([`reserve`]), under the
//! lock of the workspace, and only if both sums are below their limits then. Afterwards the number is put
//! right ([`Db::settle_ai_usage`]). So twenty questions at once pass a limit by one call at most, and a server
//! that stops in between has counted too much, never too little. A row goes after 400 days (`cleanup.rs`).

use sqlx::PgConnection;
use sqlx::types::time::{Date, OffsetDateTime};
use zettel_api::{AiConnectionId, Timestamp, UserId, WorkspaceId};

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

/// Whether a member may use more of a connection today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Room {
    Left {
        /// Today, in UTC.
        day: Date,
    },
    UsedUp {
        resets_at: Timestamp,
    },
}

#[derive(sqlx::FromRow)]
struct RoomRow {
    person_limit: i64,
    workspace_limit: i64,
    person: i64,
    workspace: i64,
    day: Date,
    resets_at: OffsetDateTime,
}

/// What `person` and their workspace have left of `connection` today. `None` if the connection is gone.
///
/// Whoever decides by this holds the lock of the workspace, so nobody takes anything meanwhile.
pub(super) async fn room(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    person: UserId,
    connection: AiConnectionId,
) -> Result<Option<Room>, DbError> {
    let row: Option<RoomRow> = sqlx::query_as(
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
    .bind(connection.0)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|row| {
        if row.person < row.person_limit && row.workspace < row.workspace_limit {
            Room::Left { day: row.day }
        } else {
            Room::UsedUp {
                resets_at: row.resets_at.into(),
            }
        }
    }))
}

/// What one call to a provider has taken beforehand. [`Db::settle_ai_usage`] takes it back for what the call
/// used. One that nobody settles stays counted.
#[derive(Debug)]
pub struct Reservation {
    workspace: WorkspaceId,
    person: UserId,
    connection: AiConnectionId,
    day: Date,
    counted: i64,
}

/// Takes `about_to_send` tokens and [`FOR_THE_ANSWER`] for a call by `person`, on a day that [`room`] has
/// said there is room on, in the same transaction.
pub(super) async fn reserve(
    conn: &mut PgConnection,
    (workspace, person): (WorkspaceId, UserId),
    connection: AiConnectionId,
    day: Date,
    about_to_send: u32,
) -> Result<Reservation, DbError> {
    let counted = i64::from(about_to_send) + i64::from(FOR_THE_ANSWER);
    sqlx::query(
        "INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (workspace_id, user_id, connection_id, day)
         DO UPDATE SET counted = ai_usage.counted + EXCLUDED.counted",
    )
    .bind(workspace.0)
    .bind(person.0)
    .bind(connection.0)
    .bind(day)
    .bind(counted)
    .execute(conn)
    .await?;
    Ok(Reservation {
        workspace,
        person,
        connection,
        day,
        counted,
    })
}

impl Db {
    /// Puts what a call has taken beforehand right, now that the provider has said what it used: nothing, if
    /// the call never got an answer.
    ///
    /// The server does this after a call, for whoever asked. It decides nothing, so it takes no lock, and a
    /// member who has left meanwhile has no row to put right.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn settle_ai_usage(
        &self,
        reserved: Reservation,
        used: Tokens,
    ) -> Result<(), DbError> {
        let counted = i64::try_from(used.counted()).unwrap_or(i64::MAX);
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
