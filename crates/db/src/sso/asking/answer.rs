//! What came of asking, for all answers but a refusal. Each of them ends what a refusal before it had begun: only two
//! that follow each other say something about the person.

use std::time::SystemTime;

use sqlx::PgConnection;
use time::OffsetDateTime;

use super::note::{Came, Noted, note};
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
    /// The person has signed in since, was enabled or disabled by an admin, or is not connected any more. What the
    /// provider said is older than that.
    TooLate,
}

/// When the question began that was just answered: what the provider's list has said since is newer (`sso/scim`).
async fn asked_at(conn: &mut PgConnection, asking: &Asking) -> Result<Option<SystemTime>, DbError> {
    let at: Option<Option<OffsetDateTime>> = sqlx::query_scalar(
        "SELECT accepted_at FROM sso_refresh_tokens WHERE issuer = $1 AND subject = $2",
    )
    .bind(&asking.issuer)
    .bind(&asking.subject)
    .fetch_optional(conn)
    .await?;
    Ok(at.flatten().map(SystemTime::from))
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
        let is_in_time =
            note(tx.conn(), asking, Came::Known(person.refresh)).await? == Noted::Newest;
        let is_back = is_in_time
            && !is_enabled
            && let_in_again(tx.conn(), asking.user, &asking.issuer).await?;
        let heard = if is_in_time && (is_enabled || is_back) {
            let is_known = groups.is_some();
            let said_at = asked_at(tx.conn(), asking).await?;
            ProviderPerson { said_at, ..*person }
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

    /// For what is all there is to write down. A second time finds it stored.
    pub(super) async fn note_alone(
        &self,
        asking: &Asking,
        came: Came<'_>,
    ) -> Result<Noted, DbError> {
        let mut tx = self.write(Unnamed::Machine).await?;
        let noted = note(tx.conn(), asking, came).await?;
        tx.commit().await?;
        Ok(noted)
    }

    /// The provider did not get the token. Somebody else comes first now, or one person whose question fails each time
    /// would keep all others from being asked about.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn was_not_asked(&self, asking: &Asking) -> Result<(), DbError> {
        self.note_alone(asking, Came::NotAsked).await?;
        Ok(())
    }

    /// The provider got the token, and nobody knows what became of it. It is asked again soon: many take a used one
    /// once more, for a short time. Saying so twice changes nothing more.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn got_no_answer(&self, asking: &Asking) -> Result<(), DbError> {
        self.note_alone(asking, Came::Unheard).await?;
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
        self.note_alone(asking, Came::Unusable(next)).await?;
        Ok(())
    }

    /// No key of the server opens this token. It is kept, because the key that does may be missing for now, and nobody is asked
    /// about with it: see [`Db::try_closed_tokens_again`]. Nothing happens to the person, whose next sign-in brings another
    /// one.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn set_token_aside(&self, asking: &Asking) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE sso_refresh_tokens SET closed_at = now(), asked_at = NULL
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

    /// A server that starts may have another key than the one before it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn try_closed_tokens_again(&self) -> Result<(), DbError> {
        sqlx::query("UPDATE sso_refresh_tokens SET closed_at = NULL WHERE closed_at IS NOT NULL")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Gives a token up that is good for nothing any more. Nothing happens to the person, and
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
