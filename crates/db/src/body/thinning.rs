//! Fewer versions of a page as they get older: one for each ten minutes of the first day, then one for each hour of a
//! week, one for each day of 90 days, and one for each month after that.
//!
//! Of the versions of one such stretch of time the last one stays, so a version goes if the next one is of the same
//! stretch. Stretches lie within longer ones, all by the same clock (UTC). So it makes no difference how often the server has
//! looked at a version, or that it was off for a month.
//!
//! - The newest version of a page has no next one, and stays.
//! - One with a name stays. For those before it, it is the next one like any other.
//! - One that was kept because the text was about to be replaced is the only way back from that, and whoever replaced it
//!   was told so. For a week it stays whatever comes after it. After that it stays until it is 90 days old if a person has
//!   changed the text since the version before it. If only programs have, it goes by the schedule like any other: a
//!   program that writes a page anew every ten minutes would keep thousands. What a person had written is in the first
//!   version of such a row, and that one stays.
//! - Whoever has contributed to a version that goes has contributed to the next one that stays.
//!
//! `page_revision.thinned` is the last step that has looked at a version. A step reads the versions that have become old
//! enough for it since, with the next one of each, and nothing else.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::VersionCause;

use super::Writer;
use crate::codec::decode;
use crate::steps::in_time;
use crate::{Db, DbError};

/// How many versions one call looks at for each step.
const MOST: i32 = 2_000;

/// Why a version is there, and who has written what is in it, as far as that decides how long it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    /// People or programs were writing, and some time had passed.
    AsTimePasses,
    /// The text was about to be replaced: this is the way back to what a person had written.
    AsTheWayBackToAPerson,
    /// The same, and only programs had written since the version before.
    AsTheWayBackToAProgram,
}

impl Kept {
    /// Whether it stays in a step that leaves one of each such stretch, although a later one is of the same.
    fn outlasts(self, stretch: Stretch) -> bool {
        match (self, stretch) {
            (Self::AsTimePasses, _)
            | (Self::AsTheWayBackToAProgram, Stretch::Day)
            | (_, Stretch::Month) => false,
            (Self::AsTheWayBackToAPerson, Stretch::Day)
            | (_, Stretch::TenMinutes | Stretch::Hour) => true,
        }
    }
}

/// Of what one version stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stretch {
    TenMinutes,
    Hour,
    Day,
    Month,
}

impl Stretch {
    /// The number of the stretch in which something was.
    fn of(self, at: OffsetDateTime) -> i64 {
        let every = |seconds| at.unix_timestamp().div_euclid(seconds);
        match self {
            Self::TenMinutes => every(10 * 60),
            Self::Hour => every(60 * 60),
            Self::Day => every(24 * 60 * 60),
            Self::Month => {
                let day = at.to_offset(sqlx::types::time::UtcOffset::UTC).date();
                i64::from(day.year()) * 12 + i64::from(u8::from(day.month()))
            }
        }
    }
}

const DAY: u64 = 24 * 60 * 60;

/// The age at which each step begins. All versions of a stretch are there by then.
const STEPS: [(Duration, Stretch); 4] = [
    (Duration::from_secs(10 * 60), Stretch::TenMinutes),
    (Duration::from_secs(DAY), Stretch::Hour),
    (Duration::from_secs(7 * DAY), Stretch::Day),
    (Duration::from_secs(90 * DAY), Stretch::Month),
];

/// A version that is old enough for the next step.
#[derive(Debug, Clone, FromRow)]
struct Due {
    now: OffsetDateTime,
    workspace_id: Uuid,
    page_id: Uuid,
    id: Uuid,
    generation: i32,
    seq: i64,
    created_at: OffsetDateTime,
    cause: String,
    is_named: bool,
    /// A person has written something since the version before, and not only programs.
    by_a_person: bool,
    next_id: Option<Uuid>,
    next_at: Option<OffsetDateTime>,
}

impl Due {
    /// The number of the step for a version of this age, from 1, and what stays then.
    fn step(&self) -> (i16, Stretch) {
        let age = self.now - self.created_at;
        let begun = (1..).zip(STEPS).filter(|(_, (from, _))| age >= *from);
        let last = begun.map(|(number, (_, stretch))| (number, stretch)).last();
        // It is old enough for the first, or nobody would have asked.
        last.unwrap_or((1, Stretch::TenMinutes))
    }

    fn kept(&self, by_a_person: bool) -> Result<Kept, DbError> {
        Ok(match (decode(self.cause.as_str())?, by_a_person) {
            (VersionCause::Auto, _) => Kept::AsTimePasses,
            (
                VersionCause::BeforeRestore
                | VersionCause::BeforeReplace
                | VersionCause::BeforeRestart,
                true,
            ) => Kept::AsTheWayBackToAPerson,
            (
                VersionCause::BeforeRestore
                | VersionCause::BeforeReplace
                | VersionCause::BeforeRestart,
                false,
            ) => Kept::AsTheWayBackToAProgram,
        })
    }

    /// The version that takes its place in a step that leaves one of each `stretch`. `None`: it stays.
    fn goes_for(&self, kept: Kept, stretch: Stretch) -> Option<Uuid> {
        let (next, next_at) = (self.next_id?, self.next_at?);
        let is_same = stretch.of(self.created_at) == stretch.of(next_at);
        (is_same && !self.is_named && !kept.outlasts(stretch)).then_some(next)
    }
}

/// What is to be done with all that are due.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    stay: Vec<(Uuid, Uuid, i16)>,
    /// The workspace, a version that goes, and the one that gets those who have contributed to it.
    gone: Vec<(Uuid, Uuid, Uuid)>,
}

impl Plan {
    fn of(mut due: Vec<Due>) -> Result<Self, DbError> {
        due.sort_by_key(|it| (it.page_id, it.generation, it.seq));
        let verdicts = verdicts(&due)?;
        let mut plan = Self::default();
        let mut heirs: HashMap<Uuid, Uuid> = HashMap::new();
        // The last ones first: what becomes of the next version is known then.
        for (version, goes_for) in due.iter().zip(verdicts).rev() {
            let (workspace, id) = (version.workspace_id, version.id);
            match goes_for {
                None => plan.stay.push((workspace, id, version.step().0)),
                Some(next) => {
                    let heir = heirs.get(&next).copied().unwrap_or(next);
                    heirs.insert(id, heir);
                    plan.gone.push((workspace, id, heir));
                }
            }
        }
        Ok(plan)
    }

    async fn carry_out(self, conn: &mut PgConnection) -> Result<(), DbError> {
        // While those that go are still there. Each has a list of people, and two of the same length beside it.
        let (workspaces, versions, heirs) = columns(self.gone);
        sqlx::query(
            "WITH pair AS (
               SELECT * FROM unnest($1::uuid[], $2::uuid[], $3::uuid[]) AS gone (workspace_id, id, heir)
               UNION SELECT workspace_id, heir, heir FROM unnest($1::uuid[], $3::uuid[]) AS stays (workspace_id, heir)
             ), editor AS (
               SELECT DISTINCT pair.workspace_id, pair.heir, who.person, who.via, who.token
                 FROM pair JOIN page_revision v ON v.workspace_id = pair.workspace_id AND v.id = pair.id
                CROSS JOIN unnest(v.contributors, v.contributor_vias, v.contributor_tokens) AS who (person, via, token)
             ), heir AS (
               SELECT workspace_id, heir, array_agg(person ORDER BY person, via NULLS FIRST, token) AS people,
                      array_agg(via ORDER BY person, via NULLS FIRST, token) AS vias,
                      array_agg(token ORDER BY person, via NULLS FIRST, token) AS tokens
                 FROM editor GROUP BY 1, 2
             ) UPDATE page_revision r
                  SET contributors = heir.people, contributor_vias = heir.vias, contributor_tokens = heir.tokens
                 FROM heir WHERE r.workspace_id = heir.workspace_id AND r.id = heir.heir",
        )
        .bind(&workspaces)
        .bind(&versions)
        .bind(heirs)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            "DELETE FROM page_revision r USING unnest($1::uuid[], $2::uuid[]) AS gone (workspace_id, id)
              WHERE r.workspace_id = gone.workspace_id AND r.id = gone.id",
        )
        .bind(workspaces)
        .bind(versions)
        .execute(&mut *conn)
        .await?;
        let (workspaces, versions, steps) = columns(self.stay);
        sqlx::query(
            "UPDATE page_revision r SET thinned = stays.step
               FROM unnest($1::uuid[], $2::uuid[], $3::smallint[]) AS stays (workspace_id, id, step)
              WHERE r.workspace_id = stays.workspace_id AND r.id = stays.id",
        )
        .bind(workspaces)
        .bind(versions)
        .bind(steps)
        .execute(conn)
        .await?;
        Ok(())
    }
}

/// The version that each goes for, if it goes. The first ones first: what a person has written in a version that goes is in
/// the next one from then on, and that may be the way back to it.
///
/// Whether that counts is decided by the step of a week, whatever step a version is at: the next one is looked at when it is
/// a week old, and the server may have been off until now.
fn verdicts(due: &[Due]) -> Result<Vec<Option<Uuid>>, DbError> {
    let mut inherit: HashSet<Uuid> = HashSet::new();
    due.iter()
        .map(|version| {
            let by_a_person = version.by_a_person || inherit.contains(&version.id);
            let kept = version.kept(by_a_person)?;
            if by_a_person {
                inherit.extend(version.goes_for(kept, Stretch::Day));
            }
            Ok(version.goes_for(kept, version.step().1))
        })
        .collect()
}

fn columns<A, B, C>(rows: impl IntoIterator<Item = (A, B, C)>) -> (Vec<A>, Vec<B>, Vec<C>) {
    let mut columns = (Vec::new(), Vec::new(), Vec::new());
    for (a, b, c) in rows {
        columns.0.push(a);
        columns.1.push(b);
        columns.2.push(c);
    }
    columns
}

impl Db {
    /// Looks at up to 2,000 versions for each step that have become old enough for it, and deletes those that are not to
    /// be kept. Returns how many it has looked at: at 0 nothing is left to do. It can be stopped at any time, and done
    /// again.
    ///
    /// A version that somebody is giving a name at this moment is left for the next time.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn thin_versions(&self, writer: &Writer) -> Result<usize, DbError> {
        in_time(async {
            let mut tx = self.body_pool.begin().await?;
            writer.hold(&mut tx).await?;
            // Each version is looked up by its key. Postgres cannot tell how many there are of them, and would rather go
            // through the whole table for a handful.
            sqlx::query("SELECT set_config(name, 'off', TRUE) FROM unnest(ARRAY['enable_hashjoin', 'enable_mergejoin']) name")
                .execute(&mut *tx)
                .await?;
            let due = due(&mut tx).await?;
            let count = due.len();
            if count > 0 {
                Plan::of(due)?.carry_out(&mut tx).await?;
            }
            tx.commit().await?;
            Ok(count)
        })
        .await
    }
}

async fn due(conn: &mut PgConnection) -> Result<Vec<Due>, DbError> {
    let ages = STEPS.map(|(from, _)| from.as_secs_f64());
    // The one after the last step that has looked at it. `thinned < 4` is there for the index, which has only those. The
    // next version is looked for by its page alone, which is in one workspace: with both, Postgres reads all versions of
    // the page if it does not know yet how many there are.
    let due = sqlx::query_as(
        "SELECT now() AS now, v.*, next.id AS next_id, next.created_at AS next_at
           FROM unnest($1::float8[]) WITH ORDINALITY AS step (age, number)
          CROSS JOIN LATERAL (
                SELECT workspace_id, page_id, id, generation, seq, created_at, cause, name IS NOT NULL AS is_named,
                       EXISTS (SELECT 1 FROM unnest(contributors, contributor_vias) AS who (person, via)
                                WHERE who.person IS NOT NULL AND who.via IS NULL) AS by_a_person
                  FROM page_revision
                 WHERE thinned = step.number - 1 AND thinned < 4
                   AND created_at <= now() - make_interval(secs => step.age)
                 ORDER BY created_at LIMIT $2 FOR UPDATE SKIP LOCKED) v
           LEFT JOIN LATERAL (
                SELECT n.id, n.created_at FROM page_revision n
                 WHERE n.page_id = v.page_id AND (n.generation, n.seq) > (v.generation, v.seq)
                 ORDER BY n.generation, n.seq LIMIT 1) next ON TRUE",
    );
    let due = due.bind(ages.as_slice()).bind(MOST);
    Ok(due.fetch_all(conn).await?)
}

#[cfg(test)]
#[path = "thinning_tests.rs"]
mod tests;
