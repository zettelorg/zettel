//! What came of asking, for all answers but a refusal. Each of them ends what a refusal before it had begun: only two
//! that follow each other say something about the person.

use uuid::Uuid;

use super::{Asking, SealedRefreshToken, let_in_again};
use crate::identity::locks::lock_enabled;
use crate::once::Unnamed;
use crate::sso::KnownGroups;
use crate::sso::person::ProviderPerson;
use crate::write::retry;
use crate::{Actor, Db, DbError};

/// Whether an answer still counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    InTime,
    /// The person has signed in since, was disabled, or is not connected any more. What the provider said is older
    /// than that.
    TooLate,
}

impl Db {
    /// The provider knows the person, and says this about them. Their name, and whether its group makes them an admin
    /// of the server, are as after a sign-in. With `groups` that are not known nobody stops being an admin. What else
    /// their groups give is for [`Db::follow_groups`], which comes next.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. Try again then: the token that came with this answer is the only one that is good for
    /// the next time. If somebody has asked with the older one since, it may have ended this one too, and that is
    /// written down.
    pub async fn still_there(
        &self,
        asking: &Asking,
        person: &ProviderPerson<'_>,
        (groups, admin_group): (Option<KnownGroups<'_>>, Option<&str>),
    ) -> Result<Heard, DbError> {
        retry(|| self.still_there_once(asking, person, (groups, admin_group))).await
    }

    async fn still_there_once(
        &self,
        asking: &Asking,
        person: &ProviderPerson<'_>,
        (groups, admin_group): (Option<KnownGroups<'_>>, Option<&str>),
    ) -> Result<Heard, DbError> {
        let mut tx = self.write(Unnamed::Machine).await?;
        // Whoever was suspended has their account back: the provider knows them.
        let is_enabled = lock_enabled(tx.conn(), asking.user).await?;
        let stored = sqlx::query(
            "UPDATE sso_refresh_tokens
                SET id = $4, sealed = coalesce($5, sealed),
                    given_at = CASE WHEN $5::bytea IS NULL THEN given_at ELSE now() END,
                    accepted_at = now(), accepted_age = greatest(accepted_age, now() - given_at), asked_at = NULL,
                    maybe_used = question IS DISTINCT FROM $6, refused_at = NULL, last_refused_at = NULL,
                    logged_out_at = NULL, next_at = NULL
              WHERE issuer = $1 AND subject = $2 AND id = $3",
        )
        .bind(&asking.issuer)
        .bind(&asking.subject)
        .bind(asking.id)
        .bind(Uuid::now_v7())
        .bind(person.refresh.map(SealedRefreshToken::as_bytes))
        .bind(asking.question)
        .execute(tx.conn())
        .await?;
        let is_in_time = stored.rows_affected() == 1;
        let is_back = is_in_time && !is_enabled && let_in_again(tx.conn(), asking.user).await?;
        let heard = if is_in_time && (is_enabled || is_back) {
            let is_known = groups.is_some();
            person
                .follow(
                    tx.conn(),
                    asking.user,
                    (admin_group, is_known),
                    Actor::Provider,
                )
                .await?;
            Heard::InTime
        } else {
            Heard::TooLate
        };
        tx.commit().await?;
        Ok(heard)
    }

    /// The provider did not get the token. Somebody else comes first now, or one person whose question fails each time
    /// would keep all others from being asked about.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn was_not_asked(&self, asking: &Asking) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE sso_refresh_tokens SET asked_at = NULL, refused_at = NULL, last_refused_at = NULL, next_at = now() + interval '1 minute'
              WHERE issuer = $1 AND subject = $2 AND id = $3 AND question = $4",
        )
        .bind(&asking.issuer)
        .bind(&asking.subject)
        .bind(asking.id)
        .bind(asking.question)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The provider got the token, and nobody knows what became of it. It is asked again soon: many take a used one
    /// once more, for a short time. Saying so twice changes nothing more.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn got_no_answer(&self, asking: &Asking) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE sso_refresh_tokens
                SET asked_at = NULL, refused_at = NULL, last_refused_at = NULL, maybe_used = TRUE,
                    next_at = now() + CASE WHEN maybe_used THEN interval '1 minute' ELSE interval '5 seconds' END
              WHERE issuer = $1 AND subject = $2 AND id = $3 AND question = $4 AND asked_at IS NOT NULL",
        )
        .bind(&asking.issuer)
        .bind(&asking.subject)
        .bind(asking.id)
        .bind(asking.question)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The provider took the token, and said something about the person that cannot be used. `next` is for the next
    /// time. Without it, the one that it took may be used up.
    ///
    /// # Errors
    ///
    /// Fails if the query fails. Try again then, as for [`Db::still_there`].
    pub async fn was_answered_badly(
        &self,
        asking: &Asking,
        next: Option<&SealedRefreshToken>,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE sso_refresh_tokens
                SET id = $4, sealed = coalesce($5, sealed),
                    given_at = CASE WHEN $5::bytea IS NULL THEN given_at ELSE now() END,
                    asked_at = NULL, refused_at = NULL, last_refused_at = NULL, maybe_used = $5::bytea IS NULL OR question IS DISTINCT FROM $6,
                    next_at = now() + interval '5 minutes'
              WHERE issuer = $1 AND subject = $2 AND id = $3",
        )
        .bind(&asking.issuer)
        .bind(&asking.subject)
        .bind(asking.id)
        .bind(Uuid::now_v7())
        .bind(next.map(SealedRefreshToken::as_bytes))
        .bind(asking.question)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Gives a token up that is good for nothing, such as one that does not open. Nothing happens to the person, and
    /// their next sign-in brings another one. `false` if it is not there any more, or somebody has asked with it since.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn give_token_up(&self, asking: &Asking) -> Result<bool, DbError> {
        let gone = sqlx::query(
            "DELETE FROM sso_refresh_tokens WHERE issuer = $1 AND subject = $2 AND id = $3 AND question = $4",
        )
        .bind(&asking.issuer)
        .bind(&asking.subject)
        .bind(asking.id)
        .bind(asking.question)
        .execute(&self.pool)
        .await?;
        Ok(gone.rows_affected() == 1)
    }
}
