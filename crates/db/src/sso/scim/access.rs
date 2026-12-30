//! The secret, and who made it.

use std::time::Duration;

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, DisplayName, EmailAddress, OldScimSecret, ScimAccess, ScimSecret, ScimSilent,
    ScimWaiting, ScimWaitingFor, Timestamp, UserId,
};

use super::ScimCaller;
use super::hold::Sweep;
use crate::codec::decode;
use crate::identity::disabling::lock_admins;
use crate::principal::still_admin;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal, SecretHash};

/// The whole list can be long, and admins only need to see what is wrong.
const MOST_WAITING: i64 = 200;

pub(super) const NOT_ALLOWED: Refusal = Refusal::new(
    ApiErrorCode::Unauthenticated,
    "this is not the secret that an admin of this server has made for the sign-in provider",
);

#[derive(sqlx::FromRow)]
struct AccessRow {
    made_by: Option<String>,
    made_at: OffsetDateTime,
    last_used_at: Option<OffsetDateTime>,
    is_replaced: bool,
    people: i64,
    groups: i64,
    known: i64,
    unlisted: i64,
    waiting: i64,
}

#[derive(sqlx::FromRow)]
struct WaitingRow {
    user_name: String,
    name: Option<String>,
    email: Option<String>,
    has_disconnected: bool,
}

/// Whoever was last sent so long before somebody else was. authentik sends everybody every four hours, unless one of its
/// synchronisations fails.
const LONG: Duration = Duration::from_hours(24);

#[derive(sqlx::FromRow)]
struct SilentRow {
    user_id: Uuid,
    display_name: String,
    sent_at: OffsetDateTime,
    sent_since: i64,
    in_all: i64,
}

/// People with access whom the provider has not sent for long, while it has sent others. Nothing follows from it: they may be
/// gone there and the message was lost, or nothing about them has changed.
const SILENT: &str = "WITH sent AS (
      SELECT p.subject, p.is_active, p.sent_at, rank() OVER (ORDER BY p.sent_at DESC) - 1 AS sent_since,
             max(p.sent_at) OVER () AS last
        FROM scim_people p WHERE p.issuer = $1 AND p.is_listed)
    SELECT u.id AS user_id, u.display_name, s.sent_at, s.sent_since, count(*) OVER () AS in_all
      FROM sent s JOIN identities i ON i.issuer = $1 AND i.subject = s.subject
      JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
     WHERE s.is_active AND s.sent_at < s.last - $2::interval
     ORDER BY s.sent_at, lower(u.display_name), u.id LIMIT $3";

impl Db {
    /// Lets whoever has `secret` write the list. `before` says what becomes of the one that was good until now. If the
    /// provider has not used the last one yet, that is the one before it: the last one may be one that nobody has seen. The
    /// list stays.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more. Otherwise fails if a query fails.
    pub async fn make_scim_secret(
        &self,
        admin: &InstanceAdmin,
        issuer: &str,
        (secret, before): (&SecretHash<ScimSecret>, OldScimSecret),
    ) -> Result<(), DbError> {
        retry(|| self.make_scim_secret_once(admin, issuer, (secret, before))).await
    }

    async fn make_scim_secret_once(
        &self,
        admin: &InstanceAdmin,
        issuer: &str,
        (secret, before): (&SecretHash<ScimSecret>, OldScimSecret),
    ) -> Result<(), DbError> {
        let mut tx = self.write(admin).await?;
        lock_list(tx.conn()).await?;
        still_admin(tx.conn(), admin).await?;
        sqlx::query(
            "INSERT INTO scim_access (token_sha256, made_by, issuer) VALUES ($1, $2, $4)
             ON CONFLICT (singleton) DO UPDATE
                SET old_token_sha256 = CASE WHEN $3 AND scim_access.issuer = $4
                                            THEN coalesce(scim_access.old_token_sha256, scim_access.token_sha256) END,
                    issuer = $4, token_sha256 = excluded.token_sha256, made_by = excluded.made_by, made_at = now(),
                    last_used_at = NULL",
        )
        .bind(secret.as_bytes())
        .bind(admin.user_id().0)
        .bind(before == OldScimSecret::UntilTheNewOneIsUsed)
        .bind(issuer)
        .execute(tx.conn())
        .await?;
        // What another provider had written is of no use any more. Until now it could still be moved (`sso/issuer.rs`).
        for sql in [
            "DELETE FROM scim_groups WHERE issuer <> $1",
            "DELETE FROM scim_people WHERE issuer <> $1",
        ] {
            sqlx::query(sql).bind(issuer).execute(tx.conn()).await?;
        }
        InstanceAudit::ScimSecretMade {
            by: admin.user_id(),
        }
        .record(tx.conn(), Actor::Account(admin.user_id()))
        .await?;
        tx.commit().await
    }

    /// The secret opens nothing any more, and the list is deleted. Accounts stay as they are. Succeeds also when there
    /// was none.
    ///
    /// # Errors
    ///
    /// As for [`Db::make_scim_secret`].
    pub async fn turn_scim_off(&self, admin: &InstanceAdmin) -> Result<(), DbError> {
        retry(|| self.turn_scim_off_once(admin)).await
    }

    async fn turn_scim_off_once(&self, admin: &InstanceAdmin) -> Result<(), DbError> {
        let mut tx = self.write(admin).await?;
        lock_list(tx.conn()).await?;
        still_admin(tx.conn(), admin).await?;
        let gone = sqlx::query("DELETE FROM scim_access")
            .execute(tx.conn())
            .await?;
        forget_lists(tx.conn()).await?;
        if gone.rows_affected() > 0 {
            InstanceAudit::ScimTurnedOff {
                by: admin.user_id(),
            }
            .record(tx.conn(), Actor::Account(admin.user_id()))
            .await?;
        }
        tx.commit().await
    }

    /// What admins see of it. `None` while it is off.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn scim_access(
        &self,
        _admin: &InstanceAdmin,
        issuer: &str,
    ) -> Result<Option<ScimAccess>, DbError> {
        let mut conn = self.pool.acquire().await?;
        let access: Option<AccessRow> = sqlx::query_as(
            "SELECT u.display_name AS made_by, a.made_at, a.last_used_at, a.old_token_sha256 IS NOT NULL AS is_replaced,
                    (SELECT count(*) FROM scim_people WHERE issuer = $1 AND is_listed) AS people,
                    (SELECT count(*) FROM scim_groups WHERE issuer = $1) AS groups,
                    (SELECT count(*) FROM identities i JOIN scim_people p ON p.issuer = i.issuer AND p.subject = i.subject
                      WHERE i.issuer = $1 AND i.last_used_at IS NOT NULL) AS known,
                    (SELECT count(*) FROM identities i JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
                      WHERE i.issuer = $1 AND i.last_used_at IS NOT NULL
                        AND NOT EXISTS (SELECT 1 FROM scim_people p
                                         WHERE p.issuer = i.issuer AND p.subject = i.subject)) AS unlisted,
                    (SELECT count(*) FROM scim_people p
                      WHERE p.issuer = $1 AND p.is_active
                        AND NOT EXISTS (SELECT 1 FROM identities i WHERE i.issuer = p.issuer AND i.subject = p.subject))
                      AS waiting
               FROM scim_access a LEFT JOIN users u ON u.id = a.made_by WHERE a.issuer = $1",
        )
        .bind(issuer)
        .fetch_optional(&mut *conn)
        .await?;
        let Some(access) = access else {
            return Ok(None);
        };
        let waiting: Vec<WaitingRow> = sqlx::query_as(
            "SELECT p.user_name, p.name, p.email,
                    EXISTS (SELECT 1 FROM sso_disconnected d WHERE d.issuer = p.issuer AND d.subject = p.subject)
                      AS has_disconnected
               FROM scim_people p
              WHERE p.issuer = $1 AND p.is_active
                AND NOT EXISTS (SELECT 1 FROM identities i WHERE i.issuer = p.issuer AND i.subject = p.subject)
              ORDER BY lower(coalesce(p.name, p.user_name)), p.id LIMIT $2",
        )
        .bind(issuer)
        .bind(MOST_WAITING)
        .fetch_all(&mut *conn)
        .await?;
        let silent: Vec<SilentRow> = sqlx::query_as(SILENT)
            .bind(issuer)
            .bind(LONG)
            .bind(MOST_WAITING)
            .fetch_all(&mut *conn)
            .await?;
        let sweep = Sweep::read(&mut conn, issuer).await?;
        let count = |count: i64| u32::try_from(count).unwrap_or(u32::MAX);
        Ok(Some(ScimAccess {
            made_by: access.made_by.map(decode).transpose()?,
            made_at: access.made_at.into(),
            last_used_at: access.last_used_at.map(Timestamp::from),
            is_replaced: access.is_replaced,
            people: count(access.people),
            groups: count(access.groups),
            known: count(access.known),
            unlisted: count(access.unlisted),
            held_count: u32::try_from(sweep.count).unwrap_or(u32::MAX),
            held: sweep.held,
            held_seen: sweep.seen,
            waiting_count: count(access.waiting),
            silent_count: silent.first().map_or(0, |row| count(row.in_all)),
            silent: silent
                .into_iter()
                .map(is_silent)
                .collect::<Result<_, _>>()?,
            waiting: waiting.into_iter().map(waits).collect::<Result<_, _>>()?,
        }))
    }

    /// Who asks, if `secret` is good. It also notes that it was used, to the minute. The first use of a new one ends the
    /// one before.
    ///
    /// # Errors
    ///
    /// `unauthenticated` for any other. Otherwise fails if a query fails.
    pub async fn admit_scim(
        &self,
        secret: SecretHash<ScimSecret>,
        issuer: &str,
    ) -> Result<ScimCaller, DbError> {
        let is_noted: Option<bool> = sqlx::query_scalar(
            "SELECT last_used_at > now() - interval '1 minute' IS TRUE
                    AND (token_sha256 <> $1 OR old_token_sha256 IS NULL)
               FROM scim_access WHERE $1 IN (token_sha256, old_token_sha256) AND issuer = $2",
        )
        .bind(secret.as_bytes())
        .bind(issuer)
        .fetch_optional(&self.pool)
        .await?;
        match is_noted {
            None => return Err(NOT_ALLOWED.into()),
            Some(true) => {}
            Some(false) => {
                sqlx::query(
                    "UPDATE scim_access
                        SET last_used_at = now(),
                            old_token_sha256 = CASE WHEN token_sha256 = $1 THEN NULL ELSE old_token_sha256 END
                      WHERE $1 IN (token_sha256, old_token_sha256)",
                )
                .bind(secret.as_bytes())
                .execute(&self.pool)
                .await?;
            }
        }
        Ok(ScimCaller {
            secret,
            issuer: issuer.to_owned(),
        })
    }

    /// Begins a change of the list. Whoever replaces the secret or turns it off waits until that is over, or was faster.
    /// Two changes take turns, because each decides from what is on the list.
    pub(super) async fn write_list(&self, caller: &ScimCaller) -> Result<WriteTx, DbError> {
        let mut tx = self.write(crate::once::Unnamed::Machine).await?;
        let is_good: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM scim_access WHERE $1 IN (token_sha256, old_token_sha256) AND issuer = $2 FOR UPDATE",
        )
        .bind(caller.secret.as_bytes())
        .bind(&caller.issuer)
        .fetch_optional(tx.conn())
        .await?;
        is_good.ok_or(NOT_ALLOWED)?;
        // Before anything else that is locked here: suspending somebody may be about the last admin.
        lock_admins(tx.conn()).await?;
        Ok(tx)
    }
}

/// Whoever reads the list to act on it, and does not write it: nothing is added to it meanwhile. The first lock, too.
pub(in crate::sso) async fn hold_list(conn: &mut PgConnection) -> Result<(), DbError> {
    sqlx::query("SELECT 1 FROM scim_access FOR SHARE")
        .execute(conn)
        .await?;
    Ok(())
}

/// The first lock of whoever changes the secret or the list. So whoever writes the list at this moment is done, or finds
/// another secret or none.
pub(super) async fn lock_list(conn: &mut PgConnection) -> Result<(), DbError> {
    sqlx::query("SELECT 1 FROM scim_access FOR UPDATE")
        .execute(&mut *conn)
        .await?;
    lock_admins(conn).await
}

async fn forget_lists(conn: &mut PgConnection) -> Result<(), DbError> {
    for sql in ["DELETE FROM scim_groups", "DELETE FROM scim_people"] {
        sqlx::query(sql).execute(&mut *conn).await?;
    }
    Ok(())
}

fn is_silent(row: SilentRow) -> Result<ScimSilent, DbError> {
    Ok(ScimSilent {
        user_id: UserId(row.user_id),
        display_name: decode(row.display_name)?,
        last_sent_at: row.sent_at.into(),
        sent_since: u32::try_from(row.sent_since).unwrap_or(u32::MAX),
    })
}

/// Why somebody on the list has no account.
fn waits(row: WaitingRow) -> Result<ScimWaiting, DbError> {
    let email: Option<EmailAddress> = row.email.map(decode).transpose()?;
    let name: Option<DisplayName> = row.name.map(decode).transpose()?;
    Ok(ScimWaiting {
        user_name: row.user_name,
        why: if row.has_disconnected {
            ScimWaitingFor::Disconnected
        } else if email.is_some() && name.is_some() {
            ScimWaitingFor::Connection
        } else {
            ScimWaitingFor::Address
        },
        name,
        email,
    })
}
