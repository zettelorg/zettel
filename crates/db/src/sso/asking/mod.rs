//! Asking the provider about people again, without them, so that what changes there counts here within minutes.
//!
//! Each connection has at most one refresh token. Whoever has a session or an API token that would let them in is
//! asked about every [`OFTEN`], and all others every [`SELDOM`], so that no token gets old and somebody who comes back
//! is known.
//!
//! **What an answer means.** If the provider knows the person, all that it says counts as after a sign-in. If it
//! refuses the token, that alone means little. It says `invalid_grant` for somebody who was deactivated, for a token
//! that is too old or was used before, and while its own settings are wrong. So two things make this safe.
//!
//! *A mistake undoes itself.* Whoever is let go is **suspended**: their account is disabled, so nothing lets anybody in
//! with it, and nothing of it ends for good. Their public links rest, their API tokens and reset links sleep. The
//! server goes on asking about them, and as soon as the provider knows them, or lets them in, all of it is back. An
//! admin who disables an account by hand ends its links as ever.
//!
//! *There is one rule for it*, about this person and the provider, and never about how many others there are:
//!
//! 1. The provider refuses the person's token.
//! 2. After that, it takes the token of somebody else who had signed in before the person did. If the person's is older
//!    than [`YOUNG`], it has taken one from them that was at least as old. So it is well, it has not forgotten the
//!    tokens of that time, it does not end them at that age, and it does not end them so long after a sign-in, however
//!    often they are renewed. Others are asked about at once for that.
//! 3. It refuses the person's token again, a minute after the first refusal.
//!
//! All of it within ten minutes, or it begins anew with the next refusal. A token that may have been used before says
//! nothing (`maybe_used`): a server asked and never heard the answer, or the database is a backup that was restored
//! (`kept_in`). It is given up, and nothing happens to the person.
//!
//! **Nothing is counted, and nothing is concluded from somebody not being there.** Others sign in again, are deleted or
//! refused for reasons of their own, and none of that may turn "in doubt" into "gone". What happens to them can only
//! take evidence away. So nobody can find out about whoever signed in longest ago, nor about the only one there is, and
//! they stay in, listed for admins (`overview.rs`). `tests/db/sso/asking/chance.rs`
//! tries that with random people and accidents.
//!
//! What cannot be found out keeps the person in: they are listed for admins as somebody who is not asked about, until
//! the provider knows them again or they sign in.
//!
//! **What can meet whom.** An account is enabled, suspended or disabled by an admin. In each of the three:
//!
//! | What happens | enabled | suspended | disabled by an admin |
//! | --- | --- | --- | --- |
//! | they sign in at the provider | another token, and all begins anew; without one, see `distrust_token` | the same, and all of it is back | nothing: they are turned away |
//! | the provider knows them | goes on, with their name and groups of now | all of it is back | nobody asks; an answer under way changes only the token |
//! | it refuses them | the rule above; the last admin loses only the sessions from there | asked again after 45 minutes, later after 6 hours | an answer under way changes nothing |
//! | no answer, or a bad one | what a refusal began is over; if the token may be used up, the next refusal gives it up | the same; without a token only a sign-in or an admin brings them back | as for a refusal |
//! | an admin enables | nothing | enabled, and `distrust_token` | the same |
//! | an admin disables | links and reset links end | the same, and they do not come back by themselves | nothing |
//! | a reset link is used | the connection and the token go | the same, so it counts as disabled by an admin | the connection and the token go |
//! | they disconnect | the connection and the token go | they cannot | they cannot |
//! | the keeper of a link loses the page | it ends | it ends (`public/ends.rs`) | it has ended |
//! | a server starts again | whoever was being asked about is asked again after [`LEASE`], and `maybe_used` | the same | nothing |
//! | a backup is put back | the next refusal gives the token up | the same | nothing |
//! | the provider begins anew, or is another one | refused until they sign in; the tokens of another one are deleted | the same | nothing |
//!
//! **A crash.** A server says that it is asking before it does, in the database. If it is gone, the next one asks again
//! after [`LEASE`], which is within the time that a provider such as authentik still takes a used token.

mod answer;
mod due;
mod overview;
mod refusal;
mod turn_away;

use std::fmt;
use std::time::Duration;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::UserId;

use super::person::ProviderPerson;
use crate::DbError;

pub use answer::Heard;
pub use overview::AskedAbout;
pub use refusal::Refused;
pub(super) use turn_away::let_in_again;

/// How often somebody is asked about who has a way in.
pub const OFTEN: Duration = Duration::from_secs(5 * 60);

/// How often everybody else is.
pub const SELDOM: Duration = Duration::from_secs(45 * 60);

/// No provider is taken to end a token because of its age that is younger than this. More than [`SELDOM`]. How long ago
/// the person signed in is another matter: some end all that came of a sign-in after a fixed time.
const YOUNG: Duration = Duration::from_secs(60 * 60);

/// How long a server may take to ask. After that it is taken to be gone. Longer than the client of the provider
/// takes at most, and shorter than the 30 seconds that authentik goes on taking a used token.
pub const LEASE: Duration = Duration::from_secs(25);

/// A refresh token that the server has sealed. The database stores nothing else of one, and nothing here can open it.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedRefreshToken(Vec<u8>);

impl SealedRefreshToken {
    /// For the vault of the server.
    #[must_use]
    pub fn new(sealed: Vec<u8>) -> Self {
        Self(sealed)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SealedRefreshToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedRefreshToken(..)")
    }
}

/// Somebody whom a server has begun to ask about. It has to say what came of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Asking {
    pub(super) issuer: String,
    pub(super) subject: String,
    pub(super) user: UserId,
    /// Of the token.
    id: Uuid,
    token: SealedRefreshToken,
    doubt: Option<Doubt>,
    /// Whether the refusal before this one can only be about the person. See the module.
    is_proven: bool,
}

/// Why a refusal says nothing about the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doubt {
    MaybeUsed,
    FromABackup,
}

impl Asking {
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user
    }

    /// The provider's name for the person.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    #[must_use]
    pub fn token(&self) -> &SealedRefreshToken {
        &self.token
    }
}

/// Without who it is at the provider.
impl fmt::Debug for Asking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asking")
            .field("user", &self.user)
            .field("is_proven", &self.is_proven)
            .finish_non_exhaustive()
    }
}

/// Keeps the token that came with a sign-in, in the place of the one before. The caller has locked the account and
/// the connection is there. One that came without a token keeps the one from before: the address of a sign-in passes
/// through the browser, and whoever takes the wish for a token out of it must not get rid of being asked about. But that
/// one is older than the sign-in, and says nothing any more if it is refused.
pub(super) async fn keep_token(
    conn: &mut PgConnection,
    user: UserId,
    person: &ProviderPerson<'_>,
) -> Result<(), DbError> {
    let Some(token) = person.refresh else {
        return distrust_token(conn, user).await;
    };
    sqlx::query(
        "INSERT INTO sso_refresh_tokens (issuer, subject, id, sealed, kept_in)
         VALUES ($1, $2, $3, $4, 'sso_refresh_tokens'::regclass::oid::bigint)
         ON CONFLICT (issuer, subject) DO UPDATE
            SET id = excluded.id, sealed = excluded.sealed, signed_in_at = now(), given_at = now(), accepted_at = NULL,
                accepted_age = NULL, asked_at = NULL, maybe_used = FALSE, refused_at = NULL, last_refused_at = NULL,
                next_at = NULL, kept_in = excluded.kept_in",
    )
    .bind(person.issuer)
    .bind(person.subject)
    .bind(Uuid::now_v7())
    .bind(token.as_bytes())
    .execute(conn)
    .await?;
    Ok(())
}

/// Somebody else has a better word about the person than a refusal of the token that is there: they have signed in at the
/// provider since, or an admin of the server has enabled their account. The provider is asked with it at once. If it
/// takes it, all is as ever. If not, the token is given up and nothing happens to the person, as with one that may
/// have been used before (`maybe_used`). An answer that is under way comes too late.
pub(crate) async fn distrust_token(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE sso_refresh_tokens t
            SET id = gen_random_uuid(), maybe_used = TRUE, refused_at = NULL, last_refused_at = NULL, next_at = now()
           FROM identities i WHERE i.issuer = t.issuer AND i.subject = t.subject AND i.user_id = $1",
    )
    .bind(user.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// Asks about these people soon, because the provider has ended a session of theirs. It does so for somebody who
/// signs out, and also for somebody whom it deactivates. In a moment and not at once: it may tell this server
/// before it is done with that.
pub(super) async fn ask_soon(
    conn: &mut PgConnection,
    issuer: &str,
    subjects: &[&str],
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE sso_refresh_tokens SET next_at = least(next_at, now() + interval '5 seconds')
          WHERE issuer = $1 AND subject = ANY($2) AND refused_at IS NULL",
    )
    .bind(issuer)
    .bind(subjects)
    .execute(conn)
    .await?;
    Ok(())
}
