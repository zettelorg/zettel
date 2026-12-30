//! Whose turn it is.

use std::time::Duration;

use uuid::Uuid;
use zettel_api::UserId;

use super::{Asking, Doubt, LEASE, OFTEN, SELDOM, SealedRefreshToken, YOUNG};
use crate::{Db, DbError};

/// How long after the first refusal somebody is asked about again. A provider that is being changed or started anew may
/// refuse for a moment what it takes in the next.
const AGAIN: Duration = Duration::from_secs(60);

/// How long it shows that the provider is well that it knew somebody. A server that was off meanwhile has to hear it
/// again. Longer than [`AGAIN`] and what comes between.
const FRESH: Duration = Duration::from_secs(10 * 60);

#[derive(sqlx::FromRow)]
struct DueRow {
    issuer: String,
    subject: String,
    user_id: Uuid,
    id: Uuid,
    sealed: Vec<u8>,
    maybe_used: bool,
    is_from_a_backup: bool,
    is_proven: bool,
}

impl From<DueRow> for Asking {
    fn from(row: DueRow) -> Self {
        let doubt = match (row.maybe_used, row.is_from_a_backup) {
            (true, _) => Some(Doubt::MaybeUsed),
            (false, true) => Some(Doubt::FromABackup),
            (false, false) => None,
        };
        Self {
            issuer: row.issuer,
            subject: row.subject,
            user: UserId(row.user_id),
            id: row.id,
            token: SealedRefreshToken(row.sealed),
            doubt,
            is_proven: row.is_proven,
        }
    }
}

impl Db {
    /// Whoever has waited longest to be asked about at the provider `issuer`, if it is anybody's turn. Until the
    /// caller says what came of it, or [`LEASE`] is over, no other server gets them.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn ask_about(&self, issuer: &str) -> Result<Option<Asking>, DbError> {
        // `known`: everybody at the provider `$1` who can be asked about, with how old a refused token was. `heard`: for
        // each open refusal, who was known to the provider since, and shows by that it is well: see the module. `shown`:
        // whose refusal is about them, because more people were known than were refused around that time. `open`: the
        // other refusals. As long as there is one, everybody who could show something about it and has not is `due`.
        //
        // The last part looks at `asked_at` once more: another server may have been faster, and Postgres then looks at
        // the row as it is now, but not at what was made of it.
        let row: Option<DueRow> = sqlx::query_as(
            "WITH known AS MATERIALIZED (
       SELECT t.issuer, t.subject, t.signed_in_at, t.given_at, t.accepted_at, t.accepted_age, t.refused_at, t.next_at,
              t.refused_at - t.given_at AS refused_age, u.id AS user_id,
              EXISTS (SELECT 1 FROM sessions s
                       WHERE s.user_id = u.id AND s.expires_at > now()
                         AND s.last_seen_at > now() - interval '30 days')
              OR EXISTS (SELECT 1 FROM api_tokens a WHERE a.user_id = u.id AND a.expires_at > now())
                AS has_a_way_in
         FROM sso_refresh_tokens t
         JOIN identities i ON i.issuer = t.issuer AND i.subject = t.subject
         JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
        WHERE t.issuer = $1
     ), heard AS MATERIALIZED (
       SELECT k.subject, count(*) AS known FROM known k JOIN known w
           ON w.refused_at IS NULL AND w.signed_in_at < k.refused_at
          AND w.accepted_at > greatest(k.refused_at, now() - $7)
          AND w.accepted_age >= k.refused_age - $2
        GROUP BY k.subject
     ), shown AS MATERIALIZED (
       SELECT h.subject FROM heard h JOIN known k ON k.subject = h.subject
        WHERE h.known > (SELECT count(*) FROM known o
                          WHERE o.subject <> k.subject AND o.refused_at > k.refused_at - interval '1 day')
     ), proven AS MATERIALIZED (
       SELECT k.subject FROM known k
        WHERE k.refused_at <= now() - $6 AND k.subject IN (SELECT subject FROM shown)
     ), open AS MATERIALIZED (
       SELECT k.refused_at, k.refused_age FROM known k
        WHERE k.refused_at IS NOT NULL AND k.subject NOT IN (SELECT subject FROM shown)
     ), due AS MATERIALIZED (
       SELECT k.issuer, k.subject, k.user_id, k.given_at, k.subject IN (SELECT subject FROM proven) AS is_proven,
              CASE WHEN k.subject IN (SELECT subject FROM proven) THEN '-infinity'
                   WHEN k.next_at IS NOT NULL THEN k.next_at
                   WHEN k.refused_at IS NULL
                        AND EXISTS (SELECT 1 FROM open o
                                     WHERE k.signed_in_at < o.refused_at
                                       AND greatest(k.accepted_age, now() - k.given_at) >= o.refused_age - $2
                                       AND coalesce(k.accepted_at, '-infinity') <= greatest(o.refused_at, now() - $7))
                   THEN now()
                   ELSE coalesce(k.accepted_at, k.given_at) + CASE WHEN k.has_a_way_in THEN $3 ELSE $4 END
              END AS due_at
         FROM known k
     ), next AS MATERIALIZED (
       SELECT d.*, t.asked_at IS NOT NULL AS was_given_up
         FROM due d JOIN sso_refresh_tokens t ON t.issuer = d.issuer AND t.subject = d.subject
        WHERE d.due_at <= now() AND (t.asked_at IS NULL OR t.asked_at < now() - $5)
        ORDER BY d.due_at, d.given_at, d.subject LIMIT 1 FOR UPDATE OF t SKIP LOCKED
     )
     UPDATE sso_refresh_tokens t SET asked_at = now(), maybe_used = t.maybe_used OR n.was_given_up
       FROM next n WHERE t.issuer = n.issuer AND t.subject = n.subject
     RETURNING t.issuer, t.subject, n.user_id, t.id, t.sealed, t.maybe_used, n.is_proven,
               t.kept_in <> 'sso_refresh_tokens'::regclass::oid::bigint AS is_from_a_backup",
        )
            .bind(issuer)
            .bind(YOUNG)
            .bind(OFTEN)
            .bind(SELDOM)
            .bind(LEASE)
            .bind(AGAIN)
            .bind(FRESH)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Asking::from))
    }
}
