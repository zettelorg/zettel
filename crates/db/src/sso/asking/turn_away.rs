//! Somebody whom the provider has let go, and who may be back one day.

use std::time::SystemTime;

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{DisabledBy, SessionId, UserId};

use super::due::FRESH;
use super::note::{Came, Noted, note};
use super::{Asking, Refused};
use crate::identity::disabling::{disable_account, enable_account, is_last_admin, lock_admins};
use crate::identity::locks::lock_enabled;
use crate::once::Unnamed;
use crate::write::{WriteTx, retry};
use crate::{AccountSignal, Actor, Db, DbError, InstanceAudit};

impl Db {
    /// Suspends the account, but not that of the last admin of the server: a mistake at the provider must leave somebody
    /// who can put it right.
    pub(super) async fn turn_away(&self, asking: &Asking) -> Result<Refused, DbError> {
        retry(|| self.turn_away_once(asking)).await
    }

    async fn turn_away_once(&self, asking: &Asking) -> Result<Refused, DbError> {
        let mut tx = self.write(Unnamed::Machine).await?;
        lock_admins(tx.conn()).await?;
        let user = asking.user;
        let is_enabled = lock_enabled(tx.conn(), user).await?;
        // Whoever signs in locks the account too, and brings another token.
        // The token stays: they are asked about again, and the provider may know them one day.
        let noted = note(tx.conn(), asking, Came::Refused).await?;
        if !is_enabled || noted == Noted::TooLate {
            return Ok(Refused::TooLate);
        }
        let refused = if is_last_admin(tx.conn(), user).await? {
            // They stay enabled, so this refusal is not one to begin with: it would be proven again in a minute.
            sqlx::query(
                "UPDATE sso_refresh_tokens SET last_refused_at = now() - $3 WHERE issuer = $1 AND subject = $2",
            )
            .bind(&asking.issuer)
            .bind(&asking.subject)
            .bind(FRESH)
            .execute(tx.conn())
            .await?;
            end_sessions_from(&mut tx, user, &asking.issuer).await?;
            Refused::LastAdmin
        } else {
            disable_account(&mut tx, user, DisabledBy::Provider).await?;
            InstanceAudit::SsoAccountDisabled { user }
                .record(tx.conn(), Actor::Provider)
                .await?;
            Refused::Suspended
        };
        tx.commit().await?;
        Ok(refused)
    }
}

async fn end_sessions_from(tx: &mut WriteTx, user: UserId, issuer: &str) -> Result<(), DbError> {
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM sessions s USING sso_sessions o
          WHERE o.session_id = s.id AND s.user_id = $1 AND o.issuer = $2 RETURNING s.id",
    )
    .bind(user.0)
    .bind(issuer)
    .fetch_all(tx.conn())
    .await?;
    for id in ended {
        tx.signal(AccountSignal::SessionEnded(SessionId(id)));
    }
    Ok(())
}

/// Whether the account is disabled because the provider had let them go, and it let them in after that: at `said_at`, or
/// now. The caller has locked the account.
pub(in crate::sso) async fn can_be_back(
    conn: &mut PgConnection,
    user: UserId,
    said_at: Option<SystemTime>,
) -> Result<bool, DbError> {
    let can: Option<bool> = sqlx::query_scalar(
        "SELECT disabled_by_provider AND ($2::timestamptz IS NULL OR disabled_at <= $2) FROM users WHERE id = $1",
    )
    .bind(user.0)
    .bind(said_at.map(OffsetDateTime::from))
    .fetch_optional(conn)
    .await?;
    Ok(can.unwrap_or(false))
}

/// Enables the account of somebody whom the provider lets in or knows again, if it was the provider that had let them
/// go. The caller has locked the account. `false` if an admin disabled it.
pub(in crate::sso) async fn let_in_again(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<bool, DbError> {
    let is_ours: Option<bool> =
        sqlx::query_scalar("SELECT disabled_by_provider FROM users WHERE id = $1")
            .bind(user.0)
            .fetch_optional(&mut *conn)
            .await?;
    if is_ours != Some(true) {
        return Ok(false);
    }
    enable_account(conn, user).await?;
    InstanceAudit::SsoAccountEnabled { user }
        .record(conn, Actor::Provider)
        .await?;
    Ok(true)
}
