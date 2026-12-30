//! The provider says that somebody's session there is over.

use std::fmt;
use std::time::{Duration, SystemTime};

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::SessionId;

use super::asking::heard_of_a_logout;
use crate::once::Unnamed;
use crate::write::retry;
use crate::{AccountSignal, Db, DbError};

/// How far the clocks of the provider and of this server may be apart.
pub(super) const CLOCK_SKEW: Duration = Duration::from_secs(60);

/// What is over at the provider, as its verified token says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProviderLogout<'a> {
    /// One session of a person, and those of theirs here that do not say which one they belong to.
    SessionOf {
        subject: &'a str,
        sid: &'a str,
    },
    Session(&'a str),
    /// Every session of a person.
    AllOf(&'a str),
}

impl fmt::Debug for ProviderLogout<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SessionOf { .. } => "SessionOf(..)",
            Self::Session(_) => "Session(..)",
            Self::AllOf(_) => "AllOf(..)",
        })
    }
}

impl<'a> ProviderLogout<'a> {
    fn sid(self) -> Option<&'a str> {
        match self {
            Self::SessionOf { sid, .. } | Self::Session(sid) => Some(sid),
            Self::AllOf(_) => None,
        }
    }

    fn subject(self) -> Option<&'a str> {
        match self {
            Self::SessionOf { subject, .. } | Self::AllOf(subject) => Some(subject),
            Self::Session(_) => None,
        }
    }
}

impl Db {
    /// Ends the sessions that `ended` names. Also forgets what somebody who logged in there was about to
    /// connect, or to let the desktop app in with, because that would begin such a session. Says how many there
    /// were of all of them.
    ///
    /// If the server asks this provider about people again, it does so soon for whoever is named: maybe they did not
    /// sign out, and are gone. If the provider then refuses to say more about them, that is so.
    ///
    /// Only sessions that began before `issued_at`, give or take a minute: a token may arrive late, and
    /// authentik keeps the name of a session after its end.
    ///
    /// It leaves the reset links alone that somebody made for others as an admin through the provider's
    /// group, and that is on purpose: a provider sends the same for an ordinary sign-out as for somebody it
    /// has thrown out. An admin who makes a link and signs out in the evening would void it, and whoever
    /// got it would never learn why. A link ends when an admin takes the role away or disables the account,
    /// and after 24 hours.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn end_provider_sessions(
        &self,
        issuer: &str,
        ended: ProviderLogout<'_>,
        issued_at: SystemTime,
    ) -> Result<u64, DbError> {
        retry(|| self.end_provider_sessions_once(issuer, ended, issued_at)).await
    }

    async fn end_provider_sessions_once(
        &self,
        issuer: &str,
        ended: ProviderLogout<'_>,
        issued_at: SystemTime,
    ) -> Result<u64, DbError> {
        let before = OffsetDateTime::from(issued_at) + CLOCK_SKEW;
        let mut tx = self.write(Unnamed::Machine).await?;
        // Before the accounts: see `app.rs`.
        let for_the_app = forget_app_sign_ins(tx.conn(), issuer, ended, before).await?;
        lock_accounts(tx.conn(), issuer, ended).await?;
        let sessions: Vec<(Uuid, String)> = sqlx::query_as(
            "DELETE FROM sessions s USING sso_sessions o
              WHERE o.session_id = s.id AND o.issuer = $1 AND s.created_at < $4
                AND (o.sid = $2 OR (o.subject = $3 AND (o.sid IS NULL OR $2 IS NULL)))
             RETURNING s.id, o.subject",
        )
        .bind(issuer)
        .bind(ended.sid())
        .bind(ended.subject())
        .bind(before)
        .fetch_all(tx.conn())
        .await?;
        let questions = sqlx::query(
            "DELETE FROM sso_pending_links
              WHERE issuer = $1 AND auth_time < $4
                AND (sid = $2 OR (subject = $3 AND (sid IS NULL OR $2 IS NULL)))",
        )
        .bind(issuer)
        .bind(ended.sid())
        .bind(ended.subject())
        .bind(before)
        .execute(tx.conn())
        .await?
        .rows_affected();
        let count = [
            for_the_app,
            questions,
            u64::try_from(sessions.len()).unwrap_or(u64::MAX),
        ]
        .into_iter()
        .fold(0, u64::saturating_add);
        let known = sessions.iter().map(|(_, subject)| subject.as_str());
        let known: Vec<&str> = known.chain(ended.subject()).collect();
        heard_of_a_logout(tx.conn(), issuer, &known, issued_at.into()).await?;
        for (id, _) in sessions {
            tx.signal(AccountSignal::SessionEnded(SessionId(id)));
        }
        tx.commit().await?;
        Ok(count)
    }
}

/// What the app has not taken yet. Whoever takes it at this moment is waited for, and has begun a session then.
async fn forget_app_sign_ins(
    conn: &mut PgConnection,
    issuer: &str,
    ended: ProviderLogout<'_>,
    before: OffsetDateTime,
) -> Result<u64, DbError> {
    let forgotten = sqlx::query(
        "DELETE FROM sso_app_sign_ins
          WHERE issuer = $1 AND created_at < $4
            AND (sid = $2 OR (subject = $3 AND (sid IS NULL OR $2 IS NULL)))",
    )
    .bind(issuer)
    .bind(ended.sid())
    .bind(ended.subject())
    .bind(before)
    .execute(conn)
    .await?;
    Ok(forgotten.rows_affected())
}

/// Locks every account that this may be about. A sign-in or a yes that is under way holds one of them
/// until it is stored, so the statements that follow see the session it made.
async fn lock_accounts(
    conn: &mut PgConnection,
    issuer: &str,
    ended: ProviderLogout<'_>,
) -> Result<(), DbError> {
    sqlx::query(
        "SELECT 1 FROM users WHERE id IN (
           SELECT user_id FROM identities WHERE issuer = $1 AND subject = $3
           UNION
           SELECT s.user_id FROM sso_sessions o JOIN sessions s ON s.id = o.session_id
            WHERE o.issuer = $1 AND o.sid = $2
           UNION
           SELECT user_id FROM sso_pending_links
            WHERE issuer = $1 AND (sid = $2 OR subject = $3))
          ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(issuer)
    .bind(ended.sid())
    .bind(ended.subject())
    .execute(conn)
    .await?;
    Ok(())
}
