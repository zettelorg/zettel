//! The first connection of a program, which may have to wait for Postgres.
//!
//! After a power cut, or when a cluster moves things about, Postgres can take minutes. A server that gave up meanwhile
//! would be started again after a pause that gets longer each time, and stay away long after Postgres is back. So it
//! waits, and says in its log what for. What no waiting helps with, such as a wrong password, ends it at once. A
//! command does not wait for long: somebody sits before it.

use std::time::Duration;

use anyhow::anyhow;
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection as _, PgConnection};
use tokio::time::{Instant, timeout};

use crate::connect::{Use, is_of_use};
use crate::error::is_unavailable;

/// How long a server that starts waits for Postgres.
pub(crate) const FOR_A_SERVER: Duration = Duration::from_secs(5 * 60);

/// How long a command does.
pub(crate) const FOR_A_COMMAND: Duration = Duration::from_secs(5);

/// How long one try may take. A firewall that swallows what is sent answers nothing at all.
const ONE_TRY: Duration = Duration::from_secs(5);

/// Between two tries. Each time twice as long.
const FIRST_PAUSE: Duration = Duration::from_millis(250);
const LONGEST_PAUSE: Duration = Duration::from_secs(5);

/// How often the log says that it still waits.
const SAY: Duration = Duration::from_secs(5);

/// What to try if the address looks as if it ends in the middle of the password.
pub(crate) const SPECIAL: &str =
    "If the password has a /, ? or # in it, write %2F, %3F or %23 instead: the address ends there";

/// Whether there is an `@` after the part of the address that has the host. Then what looks like the host and the
/// port may be the user and the beginning of the password, and must not be shown.
pub(crate) fn may_be_cut(database_url: &str) -> bool {
    let address = database_url.split_once("://").map(|(_, rest)| rest);
    let rest = address.and_then(|rest| rest.split_once(['/', '?', '#']));
    rest.is_some_and(|(_, rest)| rest.contains('@'))
}

/// Why one try has brought no connection.
#[derive(Debug)]
enum Unreached {
    /// Nothing came back in time.
    Silent,
    /// There is no way to it, or it does not let this program in.
    Refused(sqlx::Error),
    /// There is a connection, and what it leads to cannot be used, or not yet.
    OfNoUse(sqlx::Error),
}

impl Unreached {
    /// Whether waiting can help. A network, a name that is not known yet and a server that starts come round by
    /// themselves, and a wrong password does not.
    fn may_pass(&self) -> bool {
        match self {
            Self::Silent | Self::OfNoUse(_) => true,
            Self::Refused(sqlx::Error::Io(_)) => true,
            // Whatever else it says that is no answer of Postgres means that something else listens there.
            Self::Refused(error) => error.as_database_error().is_some() && is_unavailable(error),
        }
    }

    /// For whoever has just written the settings.
    fn explain(self, database_url: &str, options: &PgConnectOptions) -> anyhow::Error {
        match self {
            Self::Silent => anyhow!(nothing_answers(database_url, options)),
            Self::Refused(error @ sqlx::Error::Io(_)) => {
                anyhow::Error::from(error).context(nothing_answers(database_url, options))
            }
            // It does answer: it is still starting, has no connection left, or does not know this user.
            Self::Refused(error) | Self::OfNoUse(error) => {
                anyhow::Error::from(error).context("connecting to DATABASE_URL")
            }
        }
    }
}

fn nothing_answers(database_url: &str, options: &PgConnectOptions) -> String {
    if may_be_cut(database_url) {
        return format!("nothing answers where DATABASE_URL leads. {SPECIAL}");
    }
    format!(
        "nothing answers at {}:{}, where DATABASE_URL leads. Is Postgres running there, and can this machine reach it?",
        options.get_host(),
        options.get_port()
    )
}

/// A connection of no pool and without the limits of one, because a migration may take long. It tries for `limit`, and
/// ends at once where that cannot help.
///
/// # Errors
///
/// Fails in the words for whoever wrote the address, after the last try as well as after the first one.
pub(crate) async fn reach(
    database_url: &str,
    options: &PgConnectOptions,
    purpose: Use,
    limit: Duration,
) -> anyhow::Result<PgConnection> {
    let (began, mut pause) = (Instant::now(), FIRST_PAUSE);
    let mut said: Option<Instant> = None;
    let mut before: Option<anyhow::Error> = None;
    loop {
        let left = limit.saturating_sub(began.elapsed());
        let failed = match try_once(options, purpose, left.min(ONE_TRY)).await {
            Ok(conn) => return Ok(conn),
            Err(failed) => failed,
        };
        let is_over = !failed.may_pass() || began.elapsed() + pause >= limit;
        // The last try may have had no time to hear anything, and says nothing about the reason then.
        let was_cut_short = matches!(failed, Unreached::Silent) && left < ONE_TRY;
        let error = match before.filter(|_| was_cut_short) {
            Some(before) => before,
            None => failed.explain(database_url, options),
        };
        if is_over {
            return Err(error);
        }
        if said.is_none_or(|at| at.elapsed() >= SAY) {
            said = Some(Instant::now());
            tracing::warn!("waiting for Postgres: {error:#}");
        }
        before = Some(error);
        tokio::time::sleep(pause).await;
        pause = LONGEST_PAUSE.min(pause * 2);
    }
}

async fn try_once(
    options: &PgConnectOptions,
    purpose: Use,
    limit: Duration,
) -> Result<PgConnection, Unreached> {
    let mut conn = match timeout(limit, PgConnection::connect_with(options)).await {
        Ok(connected) => connected.map_err(Unreached::Refused)?,
        Err(_elapsed) => return Err(Unreached::Silent),
    };
    let is_of_use = is_of_use(&mut conn, purpose, limit).await;
    is_of_use.map_err(Unreached::OfNoUse)?;
    Ok(conn)
}

#[cfg(test)]
#[path = "reach_tests.rs"]
mod tests;
