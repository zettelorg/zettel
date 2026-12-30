//! Holding back when the list would take something from too many people at once. A wrong filter at the provider, a broken
//! synchronisation or a list that was emptied look like everybody leaving on the same day. So whoever comes after the first
//! few keeps what they have until an admin of the server says what is right.
//!
//! The admin says yes to what was shown (`would_lose`). The decision carries that out, reads from the tables what has
//! changed, and is taken back as a whole if the two differ.

use std::collections::BTreeSet;

use sha2::{Digest as _, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, ScimDecision, ScimHeld, ScimHeldAccount, UserId};

use super::group;
use crate::codec::decode;
use crate::identity::disabling::lock_admins;
use crate::identity::locks::lock_enabled;
use crate::principal::still_admin;
use crate::sso::asking::suspend;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal};

/// So many may lose something in an hour in any case.
const FEW: usize = 3;

/// And one in so many of those who have an account.
const ONE_IN: usize = 4;

/// How many are shown, and decided about at once.
const MOST: i64 = 200;

const SOMETHING_ELSE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this would do something else by now than what was shown: look at them again",
);

/// Somebody of whom the list says something now, and what is known of them from before.
#[derive(sqlx::FromRow)]
struct LosingRow {
    id: Uuid,
    is_held: bool,
    is_losing: bool,
}

/// From whom of these people the list may take something now, one after another. They are counted. All others are held.
pub(super) async fn may_lose(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
) -> Result<BTreeSet<Uuid>, DbError> {
    let everybody: Vec<LosingRow> = sqlx::query_as(
        "SELECT p.id, p.held_since IS NOT NULL AS is_held,
                coalesce(p.losing_at > now() - interval '1 hour', FALSE) AS is_losing
           FROM scim_people p JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
          WHERE p.issuer = $1",
    )
    .bind(issuer)
    .fetch_all(&mut *conn)
    .await?;
    let of = |is: fn(&LosingRow) -> bool| {
        let some = everybody.iter().filter(move |row| is(row));
        some.map(|row| row.id).collect::<BTreeSet<_>>()
    };
    let (held, mut losing) = (of(|row| row.is_held), of(|row| row.is_losing));
    let most = FEW.max(everybody.len() / ONE_IN);
    let mut may = BTreeSet::new();
    for person in people {
        let others = losing.len() - usize::from(losing.contains(person));
        if others < most && !held.contains(person) {
            may.insert(*person);
        }
        losing.insert(*person);
    }
    let allowed: Vec<Uuid> = may.iter().copied().collect();
    sqlx::query(
        "UPDATE scim_people
            SET losing_at = now(), held_since = CASE WHEN id = ANY($2) THEN NULL ELSE coalesce(held_since, now()) END
          WHERE id = ANY($1)",
    )
    .bind(people)
    .bind(allowed)
    .execute(conn)
    .await?;
    Ok(may)
}

/// Somebody who is held, and has something to lose. Whoever lost it in another way meanwhile, or has only what the
/// provider's own answers have taken since, is none of them.
#[derive(sqlx::FromRow)]
struct HeldRow {
    id: Uuid,
    user_id: Uuid,
    display_name: String,
    is_gone: bool,
    is_admin: bool,
    sessions: i64,
    groups: Vec<String>,
}

/// The people that an admin is shown, and what happens to them with a yes, in the order of their accounts.
pub(super) struct Sweep {
    rows: Vec<HeldRow>,
    pub(super) held: Vec<ScimHeld>,
    pub(super) seen: String,
    pub(super) count: i64,
}

fn seen(held: &[(Uuid, ScimHeldAccount, BTreeSet<String>)]) -> String {
    // Half of it tells two of them apart as well, and does not look like a secret.
    hex::encode(&Sha256::digest(format!("{held:?}"))[..16])
}

impl Sweep {
    pub(super) async fn read(conn: &mut PgConnection, issuer: &str) -> Result<Self, DbError> {
        let mut rows: Vec<HeldRow> = sqlx::query_as(
            "SELECT * FROM (
               SELECT p.id, i.user_id, u.display_name, NOT p.is_active AND NOT p.is_overruled AND u.disabled_at IS NULL AS is_gone,
                      u.instance_role = 'admin' AS is_admin,
                      (SELECT count(*) FROM sso_sessions o JOIN sessions s ON s.id = o.session_id
                        WHERE s.user_id = u.id AND o.issuer = p.issuer) AS sessions,
                      ARRAY(SELECT unnest(p.held_groups) INTERSECT SELECT unnest(i.provider_groups) ORDER BY 1) AS groups
                 FROM scim_people p
                 JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
                 JOIN users u ON u.id = i.user_id
                WHERE p.issuer = $1 AND p.held_since IS NOT NULL) h
              WHERE is_gone OR groups <> '{}' ORDER BY lower(display_name), user_id",
        )
        .bind(issuer)
        .fetch_all(&mut *conn)
        .await?;
        let count = i64::try_from(rows.len()).unwrap_or(i64::MAX);
        rows.truncate(usize::try_from(MOST).unwrap_or(usize::MAX));
        let mut admins: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM users WHERE instance_role = 'admin' AND disabled_at IS NULL",
        )
        .fetch_one(conn)
        .await?;
        let by_name: Vec<Uuid> = rows.iter().map(|row| row.user_id).collect();
        // Everybody who locks several accounts does it in this order.
        rows.sort_by_key(|row| row.user_id);
        let mut held = Vec::new();
        for row in &rows {
            let account = match (row.is_gone, row.is_admin && admins == 1) {
                (true, true) if row.sessions > 0 => ScimHeldAccount::LosesSessions,
                (true, true) | (false, _) => ScimHeldAccount::Stays,
                (true, false) => ScimHeldAccount::IsSuspended,
            };
            if row.is_admin && account == ScimHeldAccount::IsSuspended {
                admins -= 1;
            }
            held.push((
                row.user_id,
                account,
                row.groups.iter().cloned().collect::<BTreeSet<_>>(),
            ));
        }
        let seen = seen(&held);
        let mut shown = Vec::new();
        for user in by_name {
            for (row, (_, account, groups)) in rows.iter().zip(&held) {
                if row.user_id == user {
                    shown.push(ScimHeld {
                        user_id: UserId(user),
                        display_name: decode(row.display_name.clone())?,
                        account: *account,
                        groups: groups.iter().cloned().collect(),
                    });
                }
            }
        }
        Ok(Self {
            rows,
            held: shown,
            seen,
            count,
        })
    }

    /// Carries it out, and tells what that has changed.
    async fn apply(&self, tx: &mut WriteTx, issuer: &str) -> Result<String, DbError> {
        let before = self.stands(tx.conn(), issuer).await?;
        for row in &self.rows {
            let user = UserId(row.user_id);
            let is_enabled = lock_enabled(tx.conn(), user).await?;
            group::leaves(tx.conn(), issuer, row.id, &row.groups).await?;
            if is_enabled && row.is_gone {
                suspend(tx, user, issuer).await?;
            }
        }
        let after = self.stands(tx.conn(), issuer).await?;
        let mut happened = Vec::new();
        for (was, is) in before.iter().zip(&after) {
            let account = if was.is_enabled && !is.is_enabled {
                ScimHeldAccount::IsSuspended
            } else if was.sessions > 0 && is.sessions == 0 {
                ScimHeldAccount::LosesSessions
            } else {
                ScimHeldAccount::Stays
            };
            let of = |stands: &Stands| stands.groups.iter().cloned().collect::<BTreeSet<_>>();
            happened.push((
                was.user_id,
                account,
                of(was).symmetric_difference(&of(is)).cloned().collect(),
            ));
        }
        Ok(seen(&happened))
    }

    /// What everybody has who is shown, in the order of their accounts.
    async fn stands(&self, conn: &mut PgConnection, issuer: &str) -> Result<Vec<Stands>, DbError> {
        let users: Vec<Uuid> = self.rows.iter().map(|row| row.user_id).collect();
        Ok(sqlx::query_as(
            "SELECT u.id AS user_id, u.disabled_at IS NULL AS is_enabled, coalesce(i.provider_groups, '{}') AS groups,
                    (SELECT count(*) FROM sso_sessions o JOIN sessions s ON s.id = o.session_id
                      WHERE s.user_id = u.id AND o.issuer = $2) AS sessions
               FROM users u LEFT JOIN identities i ON i.user_id = u.id AND i.issuer = $2
              WHERE u.id = ANY($1) ORDER BY u.id",
        )
        .bind(users)
        .bind(issuer)
        .fetch_all(conn)
        .await?)
    }
}

#[derive(sqlx::FromRow)]
struct Stands {
    user_id: Uuid,
    is_enabled: bool,
    groups: Vec<String>,
    sessions: i64,
}

impl Db {
    /// An admin of the server has seen who is held, and says whether the list is right about them. `seen` is of what they
    /// were shown.
    ///
    /// # Errors
    ///
    /// `conflict` if it would do something else by now, or nobody is held. `forbidden` if `admin` is none any more.
    /// Otherwise fails if a query fails.
    pub async fn decide_about_held(
        &self,
        admin: &InstanceAdmin,
        issuer: &str,
        (decision, seen): (ScimDecision, &str),
    ) -> Result<(), DbError> {
        retry(|| self.decide_about_held_once(admin, issuer, (decision, seen))).await
    }

    async fn decide_about_held_once(
        &self,
        admin: &InstanceAdmin,
        issuer: &str,
        (decision, seen): (ScimDecision, &str),
    ) -> Result<(), DbError> {
        let mut tx = self.write(admin).await?;
        super::access::lock_access(tx.conn()).await?;
        lock_admins(tx.conn()).await?;
        still_admin(tx.conn(), admin).await?;
        let sweep = Sweep::read(tx.conn(), issuer).await?;
        if sweep.rows.is_empty() || sweep.seen != seen {
            return Err(SOMETHING_ELSE.into());
        }
        match decision {
            ScimDecision::Apply => {
                if sweep.apply(&mut tx, issuer).await? != seen {
                    return Err(SOMETHING_ELSE.into());
                }
            }
            ScimDecision::Keep => {}
        }
        let people: Vec<Uuid> = sweep.rows.iter().map(|row| row.id).collect();
        release(tx.conn(), &people, decision).await?;
        InstanceAudit::ScimHeldDecided {
            by: admin.user_id(),
            people: u32::try_from(people.len()).unwrap_or(u32::MAX),
            decision,
        }
        .record(tx.conn(), Actor::Account(admin.user_id()))
        .await?;
        tx.commit().await
    }
}

/// They are held no more. Whoever keeps what they have does so until the list says something new about them.
async fn release(
    conn: &mut PgConnection,
    people: &[Uuid],
    decision: ScimDecision,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE scim_people
            SET held_since = NULL, held_groups = '{}',
                losing_at = CASE WHEN $2 THEN NULL ELSE losing_at END,
                is_overruled = is_overruled OR ($2 AND NOT is_active)
          WHERE id = ANY($1)",
    )
    .bind(people)
    .bind(decision == ScimDecision::Keep)
    .execute(conn)
    .await?;
    Ok(())
}
