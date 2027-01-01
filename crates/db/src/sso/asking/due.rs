//! Whose turn it is.

use std::time::Duration;

use uuid::Uuid;
use zettel_api::UserId;

use super::{Asking, LEASE, OFTEN, SELDOM, SealedRefreshToken, YOUNG};
use crate::{Db, DbError};

/// How long after the first refusal somebody is asked about again. A provider that is being changed or started anew may
/// refuse for a moment what it takes in the next.
pub(super) const AGAIN: Duration = Duration::from_secs(60);

/// How long after a refusal it can still be shown to be about the person. After that it takes another one, and all of it
/// begins anew. Longer than [`AGAIN`] and what comes between.
pub(super) const FRESH: Duration = Duration::from_secs(10 * 60);

#[derive(sqlx::FromRow)]
struct DueRow {
    issuer: String,
    subject: String,
    user_id: Uuid,
    id: Uuid,
    sealed: Vec<u8>,
    question: Uuid,
    is_doubtful: bool,
    is_proven: bool,
}

impl From<DueRow> for Asking {
    fn from(row: DueRow) -> Self {
        Self {
            issuer: row.issuer,
            subject: row.subject,
            user: UserId(row.user_id),
            id: row.id,
            token: SealedRefreshToken(row.sealed),
            question: row.question,
            is_doubtful: row.is_doubtful,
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
        // `known`: everybody at the provider `$1` who can be asked about, with how old a refused token was when it was refused last. `tried`: whoever
        // was refused a moment ago, unless they are suspended already. `shown`: those of them whose refusal is not about
        // everybody, because somebody was accepted since who could show that (`could_show`). `proven`: who is to be
        // asked about once more, and then a refusal counts, because of that or because the provider has said that a
        // session of theirs is over. As long as somebody is tried and nothing is shown, whoever
        // could show it is `due`. The module says why it is all of this and nothing more.
        //
        // The last part looks at `asked_at` once more: another server may have been faster, and Postgres then looks at
        // the row as it is now, but not at what was made of it.
        let row: Option<DueRow> = sqlx::query_as(
            "WITH known AS MATERIALIZED (
       SELECT t.issuer, t.subject, t.signed_in_at, t.began_at, t.given_at, t.accepted_at, t.accepted_age, t.refused_at,
              t.last_refused_at, t.logged_out_at, t.next_at, u.disabled_by_provider AS is_suspended,
              t.last_refused_at - t.given_at AS refused_age, u.id AS user_id,
              EXISTS (SELECT 1 FROM sessions s
                       WHERE s.user_id = u.id AND s.expires_at > now()
                         AND s.last_seen_at > now() - interval '30 days')
              OR EXISTS (SELECT 1 FROM api_tokens a WHERE a.user_id = u.id AND a.expires_at > now())
                AS has_a_way_in
         FROM sso_refresh_tokens t
         JOIN identities i ON i.issuer = t.issuer AND i.subject = t.subject
         JOIN users u ON u.id = i.user_id AND (u.disabled_at IS NULL OR u.disabled_by_provider)
        WHERE t.issuer = $1 AND t.closed_at IS NULL
     ), tried AS MATERIALIZED (
       SELECT * FROM known WHERE last_refused_at > now() - $7 AND NOT is_suspended
     ), could_show AS MATERIALIZED (
       SELECT t.subject, w.subject AS witness,
              coalesce(w.accepted_at > t.last_refused_at
                       AND (t.refused_age <= $2 OR w.accepted_age >= t.refused_age), FALSE) AS has_shown
         FROM tried t JOIN known w
           ON w.refused_at IS NULL AND w.signed_in_at < t.began_at
          AND (t.refused_age <= $2 OR greatest(w.accepted_age, now() - w.given_at) >= t.refused_age)
     ), shown AS MATERIALIZED (
       SELECT subject FROM could_show WHERE has_shown
     ), proven AS MATERIALIZED (
       SELECT subject FROM tried
        WHERE last_refused_at <= now() - $6
          AND (subject IN (SELECT subject FROM shown) OR logged_out_at > now() - $7)
     ), asked_for AS MATERIALIZED (
       SELECT witness FROM could_show WHERE subject NOT IN (SELECT subject FROM shown)
     ), due AS MATERIALIZED (
       SELECT k.issuer, k.subject, k.user_id, k.given_at, k.subject IN (SELECT subject FROM proven) AS is_proven,
              CASE WHEN k.subject IN (SELECT subject FROM proven) THEN '-infinity'
                   WHEN k.next_at IS NOT NULL THEN k.next_at
                   WHEN k.subject IN (SELECT witness FROM asked_for) THEN now()
                   ELSE coalesce(k.accepted_at, k.given_at) + CASE WHEN k.has_a_way_in THEN $3 ELSE $4 END
              END AS due_at
         FROM known k
     ), next AS MATERIALIZED (
       SELECT d.*, t.asked_at IS NOT NULL AS was_given_up
         FROM due d JOIN sso_refresh_tokens t ON t.issuer = d.issuer AND t.subject = d.subject
        WHERE d.due_at <= now() AND (t.asked_at IS NULL OR t.asked_at < now() - $5)
        ORDER BY d.due_at, d.given_at, d.subject LIMIT 1 FOR UPDATE OF t SKIP LOCKED
     )
     UPDATE sso_refresh_tokens t SET asked_at = now(), question = gen_random_uuid(), doubted_at = CASE WHEN n.was_given_up THEN now() ELSE t.doubted_at END
       FROM next n WHERE t.issuer = n.issuer AND t.subject = n.subject
     RETURNING t.issuer, t.subject, n.user_id, t.id, t.sealed, t.question, t.doubted_at IS NOT NULL AS is_doubtful, n.is_proven",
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
