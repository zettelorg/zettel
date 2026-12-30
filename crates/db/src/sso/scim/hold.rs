//! What the list may take, and what waits for an admin of the server.
//!
//! A wrong filter at the provider, a broken synchronisation or a list that was emptied look like everybody leaving on the
//! same day. So whoever comes after the first few keeps what they have until an admin says what is right. **Accounts that
//! are suspended and groups that are left are counted apart, and held apart:** somebody who is held for a group is
//! suspended all the same once they are gone. Only what takes something counts: a group because of which somebody has
//! something, and an account that somebody has used. How many there may be depends on the accounts that somebody has used,
//! or whoever has the secret could make themselves room with accounts that they invent.
//!
//! What waits is not only what is held. Something can also be said by silence: see `round.rs`. All of it is worked out here
//! when somebody looks, so what no longer holds is not there any more, and nobody is held without being shown.
//!
//! The admin says yes to what was shown. The decision carries that out, reads from the tables what has changed, and is
//! taken back as a whole if the two differ.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest as _, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, ScimDecision, ScimGone, ScimHeld, ScimHeldAccount, UserId};

use super::gave::drop_group;
use crate::codec::decode;
use crate::identity::locks::lock_enabled;
use crate::principal::still_admin;
use crate::sso::asking::suspend;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal};

/// So many may lose something in an hour in any case.
const FEW: usize = 3;

/// And one in so many of the accounts that somebody has used.
const ONE_IN: usize = 4;

/// How many are shown, and decided about at once.
const MOST: usize = 200;

const SOMETHING_ELSE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this would do something else by now than what was shown: look at them again",
);

/// What is counted.
#[derive(Debug, Clone, Copy)]
enum Loss {
    Account,
    Group,
}

/// Whether anybody has ever had the account `i`. Whoever connected it by hand has used it before.
macro_rules! is_used {
    () => {
        "(NOT i.made_by_list OR i.last_used_at IS NOT NULL)"
    };
}

/// Who has lost something of this kind within the hour, and how many may.
async fn losing(
    conn: &mut PgConnection,
    issuer: &str,
    loss: Loss,
) -> Result<(BTreeSet<Uuid>, usize), DbError> {
    let rows: Vec<(Uuid, bool, Option<bool>, Option<bool>)> = sqlx::query_as(concat!(
        "SELECT p.id, ",
        is_used!(),
        ", p.suspended_at > now() - interval '1 hour', p.lost_at > now() - interval '1 hour'
           FROM scim_people p JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
          WHERE p.issuer = $1"
    ))
    .bind(issuer)
    .fetch_all(conn)
    .await?;
    let used = rows.iter().filter(|(_, is_used, ..)| *is_used).count();
    let recent = rows
        .into_iter()
        .filter(|(_, _, account, group)| match loss {
            Loss::Account => *account == Some(true),
            Loss::Group => *group == Some(true),
        });
    Ok((recent.map(|(id, ..)| id).collect(), FEW.max(used / ONE_IN)))
}

/// Whether the list may suspend somebody who is gone, now. If so, they are counted. If not, they are held.
pub(super) async fn may_suspend(
    conn: &mut PgConnection,
    issuer: &str,
    person: Uuid,
) -> Result<bool, DbError> {
    let (is_used, is_held): (bool, bool) = sqlx::query_as(concat!(
        "SELECT ",
        is_used!(),
        ", p.is_held FROM scim_people p JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
          WHERE p.id = $1"
    ))
    .bind(person)
    .fetch_one(&mut *conn)
    .await?;
    if !is_used {
        // Nobody is signed in with it, and nobody can be: it takes nothing from anybody.
        return Ok(true);
    }
    let (mut others, most) = losing(&mut *conn, issuer, Loss::Account).await?;
    others.remove(&person);
    let may = !is_held && others.len() < most;
    sqlx::query(
        "UPDATE scim_people SET is_held = NOT $2, suspended_at = CASE WHEN $2 THEN now() ELSE suspended_at END
          WHERE id = $1",
    )
    .bind(person)
    .bind(may)
    .execute(conn)
    .await?;
    Ok(may)
}

/// Which of these people, who all have something because of a group, may lose it now. They are counted.
pub(super) async fn may_leave(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
) -> Result<BTreeSet<Uuid>, DbError> {
    let (mut lost, most) = losing(&mut *conn, issuer, Loss::Group).await?;
    let mut may = BTreeSet::new();
    for person in people {
        let others = lost.len() - usize::from(lost.contains(person));
        if others < most {
            may.insert(*person);
            lost.insert(*person);
        }
    }
    let allowed: Vec<Uuid> = may.iter().copied().collect();
    sqlx::query("UPDATE scim_people SET lost_at = now() WHERE id = ANY($1)")
        .bind(allowed)
        .execute(conn)
        .await?;
    Ok(may)
}

/// Somebody about whom an admin has to decide.
#[derive(sqlx::FromRow)]
struct HeldRow {
    id: Uuid,
    user_id: Uuid,
    display_name: String,
    /// The list says that they are not active.
    is_said: bool,
    /// It says nothing about them any more.
    is_missing: bool,
    is_held: bool,
    is_admin: bool,
    sessions: i64,
    /// Groups that they have left.
    left_groups: Vec<String>,
    /// Groups in which the list does not have them, although nobody has said that they have left.
    unsaid_groups: Vec<String>,
}

impl HeldRow {
    fn groups(&self) -> BTreeSet<String> {
        let all = self.left_groups.iter().chain(&self.unsaid_groups);
        all.cloned().collect()
    }

    fn is_gone(&self) -> bool {
        self.is_said || self.is_missing
    }
}

/// What somebody has because of the group `$name` of the provider: `i` is their connection.
macro_rules! has_by {
    ($name:literal) => {
        concat!(
            "(EXISTS (SELECT 1 FROM membership_rules r WHERE r.user_id = i.user_id AND r.follows AND r.provider_group = ",
            $name,
            ") OR EXISTS (SELECT 1 FROM group_members m WHERE m.user_id = i.user_id AND m.provider_group = ",
            $name,
            "))"
        )
    };
}
pub(super) use has_by;

const HELD: &str = concat!(
    "WITH whole AS (SELECT settled_round_at AS began FROM scim_access WHERE issuer = $1)
     SELECT * FROM (
       SELECT p.id, i.user_id, u.display_name, p.is_held, NOT p.is_active AND NOT p.is_overruled AS is_said,
              p.is_active AND coalesce(p.sent_at < w.began, FALSE) AND coalesce(p.sent_at > p.vouched_at, TRUE) AS is_missing,
              u.instance_role = 'admin' AS is_admin,
              (SELECT count(*) FROM sso_sessions o JOIN sessions s ON s.id = o.session_id
                WHERE s.user_id = u.id AND o.issuer = p.issuer) AS sessions,
              CASE WHEN p.held_groups_at > coalesce(i.groups_named_at, '-infinity')
                   THEN ARRAY(SELECT held FROM unnest(p.held_groups) AS held
                               WHERE held = ANY(i.provider_groups) AND ",
    has_by!("held"),
    " ORDER BY held) ELSE '{}' END AS left_groups,
              CASE WHEN p.is_active AND p.sent_at >= w.began AND coalesce(i.groups_named_at, '-infinity') < w.began
                   THEN ARRAY(SELECT DISTINCT named FROM unnest(i.provider_groups) AS named
                                JOIN scim_groups g ON g.issuer = p.issuer AND g.name = named
                               WHERE named <> ALL(p.vouched_groups) AND named <> ALL(p.held_groups)
                                 AND NOT EXISTS (SELECT 1 FROM scim_groups t JOIN scim_members m ON m.group_id = t.id
                                                  WHERE t.issuer = p.issuer AND t.name = named AND t.checked_at >= w.began
                                                    AND m.person_id = p.id)
                                 AND ",
    has_by!("named"),
    " ORDER BY named) ELSE '{}' END AS unsaid_groups
         FROM scim_people p
         JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
         JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
         CROSS JOIN whole w
        WHERE p.issuer = $1) h
      WHERE is_said OR is_missing OR left_groups <> '{}' OR unsaid_groups <> '{}'
      ORDER BY lower(display_name), user_id"
);

/// The people that an admin is shown, and what happens to them with a yes, in the order of their accounts.
pub(super) struct Sweep {
    rows: Vec<HeldRow>,
    pub(super) held: Vec<ScimHeld>,
    pub(super) seen: String,
    pub(super) count: usize,
}

type Fate = (Uuid, ScimHeldAccount, BTreeSet<String>);

fn seen(fates: &[Fate]) -> String {
    // Half of it tells two of them apart as well, and does not look like a secret.
    hex::encode(&Sha256::digest(format!("{fates:?}"))[..16])
}

/// What becomes of each, one after another: the last admin of the server keeps their account.
fn fates(rows: &[HeldRow], mut admins: i64) -> Vec<Fate> {
    let fate = |row: &HeldRow| {
        let is_last = row.is_admin && admins == 1;
        let account = match (row.is_gone(), is_last) {
            (true, true) if row.sessions > 0 => ScimHeldAccount::LosesSessions,
            (true, true) | (false, _) => ScimHeldAccount::Stays,
            (true, false) => ScimHeldAccount::IsSuspended,
        };
        if row.is_admin && account == ScimHeldAccount::IsSuspended {
            admins -= 1;
        }
        (row.user_id, account, row.groups())
    };
    rows.iter().map(fate).collect()
}

impl Sweep {
    pub(super) async fn read(conn: &mut PgConnection, issuer: &str) -> Result<Self, DbError> {
        let mut rows: Vec<HeldRow> = sqlx::query_as(HELD)
            .bind(issuer)
            .fetch_all(&mut *conn)
            .await?;
        let admins: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM users WHERE instance_role = 'admin' AND disabled_at IS NULL",
        )
        .fetch_one(conn)
        .await?;
        // Of the only admin it is known what the list says, and there is nothing to decide.
        rows.retain(|row| {
            let only_said = row.is_said && !row.is_held && row.groups().is_empty();
            !(only_said && row.is_admin && admins == 1)
        });
        let count = rows.len();
        rows.truncate(MOST);
        let by_name: Vec<Uuid> = rows.iter().map(|row| row.user_id).collect();
        // Everybody who locks several accounts does it in this order.
        rows.sort_by_key(|row| row.user_id);
        let fates = fates(&rows, admins);
        let mut shown = BTreeMap::new();
        for (row, (user, account, _)) in rows.iter().zip(&fates) {
            let held = ScimHeld {
                user_id: UserId(*user),
                display_name: decode(row.display_name.clone())?,
                gone: match (row.is_said, row.is_missing) {
                    (true, _) => ScimGone::Said,
                    (false, true) => ScimGone::NotSent,
                    (false, false) => ScimGone::No,
                },
                account: *account,
                groups: row.left_groups.clone(),
                unsaid_groups: row.unsaid_groups.clone(),
            };
            shown.insert(*user, held);
        }
        Ok(Self {
            held: by_name
                .iter()
                .filter_map(|user| shown.remove(user))
                .collect(),
            seen: seen(&fates),
            rows,
            count,
        })
    }

    fn of(&self, is: impl Fn(&HeldRow) -> bool) -> Vec<Uuid> {
        let some = self.rows.iter().filter(|row| is(row));
        some.map(|row| row.id).collect()
    }

    /// Carries it out, and tells what that has changed.
    async fn apply(&self, tx: &mut WriteTx, issuer: &str) -> Result<String, DbError> {
        let before = self.stands(tx.conn(), issuer).await?;
        let mut enabled = BTreeSet::new();
        for row in &self.rows {
            if lock_enabled(tx.conn(), UserId(row.user_id)).await? {
                enabled.insert(row.user_id);
            }
        }
        self.take_groups(tx.conn(), issuer).await?;
        // As if the provider had deleted them, which it may have and nobody heard it.
        sqlx::query(
            "UPDATE scim_people SET is_active = FALSE, is_listed = FALSE WHERE id = ANY($1)",
        )
        .bind(self.of(|row| row.is_missing))
        .execute(tx.conn())
        .await?;
        let gone = self.rows.iter().filter(|row| row.is_gone());
        for row in gone.filter(|row| enabled.contains(&row.user_id)) {
            suspend(tx, UserId(row.user_id), issuer).await?;
        }
        let after = self.stands(tx.conn(), issuer).await?;
        let happened = before.iter().zip(&after);
        let happened: Vec<Fate> = happened.map(|(was, is)| was.turned_into(is)).collect();
        Ok(seen(&happened))
    }

    async fn take_groups(&self, conn: &mut PgConnection, issuer: &str) -> Result<(), DbError> {
        let mut left: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
        for row in &self.rows {
            for group in row.groups() {
                left.entry(group).or_default().push(row.id);
            }
        }
        for (group, people) in &left {
            drop_group(&mut *conn, issuer, group, people).await?;
        }
        Ok(())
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

    /// Everybody keeps what they have, until the provider says something new about them.
    async fn keep(&self, conn: &mut PgConnection) -> Result<(), DbError> {
        for row in &self.rows {
            let groups: Vec<String> = row.groups().into_iter().collect();
            sqlx::query(
                "UPDATE scim_people
                    SET is_overruled = is_overruled OR $2,
                        vouched_at = CASE WHEN $3 THEN now() ELSE vouched_at END,
                        vouched_groups = ARRAY(SELECT DISTINCT unnest(vouched_groups || $4) ORDER BY 1)
                  WHERE id = $1",
            )
            .bind(row.id)
            .bind(row.is_said)
            .bind(row.is_missing)
            .bind(groups)
            .execute(&mut *conn)
            .await?;
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct Stands {
    user_id: Uuid,
    is_enabled: bool,
    groups: Vec<String>,
    sessions: i64,
}

impl Stands {
    fn turned_into(&self, is: &Self) -> Fate {
        let account = if self.is_enabled && !is.is_enabled {
            ScimHeldAccount::IsSuspended
        } else if self.sessions > 0 && is.sessions == 0 {
            ScimHeldAccount::LosesSessions
        } else {
            ScimHeldAccount::Stays
        };
        let of = |stands: &Self| stands.groups.iter().cloned().collect::<BTreeSet<_>>();
        let groups = of(self).symmetric_difference(&of(is)).cloned().collect();
        (self.user_id, account, groups)
    }
}

impl Db {
    /// An admin of the server has seen who waits, and says whether the list is right about them. `seen` is of what they
    /// were shown.
    ///
    /// # Errors
    ///
    /// `conflict` if it would do something else by now, or nobody waits. `forbidden` if `admin` is none any more.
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
        super::access::lock_list(tx.conn()).await?;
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
            ScimDecision::Keep => sweep.keep(tx.conn()).await?,
        }
        let people = sweep.of(|_| true);
        // Nothing waits for them any more.
        sqlx::query(
            "UPDATE scim_people SET is_held = FALSE, held_groups = '{}' WHERE id = ANY($1)",
        )
        .bind(&people)
        .execute(tx.conn())
        .await?;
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
