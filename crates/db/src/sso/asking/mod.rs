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
//! *Whoever is let go was refused twice, a minute apart, and between the two something showed that it is about them.* There
//! are two ways to show that. Each is about this person and the provider, and never about how many others there are:
//!
//! - **Somebody else.** After the first refusal, the provider takes the token of somebody who had signed in before the
//!   person logged in at the provider (`began_at`: a second sign-in here within the same session there may begin nothing
//!   new). If the person's token is older than [`YOUNG`], it has taken one from them that was at least as old. So it is
//!   well, it has not forgotten the tokens of that time, it does not end them at that age, and it does not end them so
//!   long after a sign-in, however often they are renewed. Others are asked about at once for that.
//! - **The provider's own word.** It says, signed, that a session of the person is over (`logout.rs`), and refuses their
//!   token right after that, which it had still taken within [`YOUNG`] before. A provider ends every session of somebody
//!   whom it deactivates. It says the same when they only sign out, but then their token is good: one for
//!   `offline_access` outlives that. This needs nobody else, so it is the only way for whoever signed in longest ago, and
//!   for the only one there is. It needs a session at the provider, which somebody may no longer have.
//!
//! All of it within ten minutes, or it begins anew with the next refusal. A token that may have been used before says
//! nothing (`doubted_at`), and is given up when it is refused: nothing happens to the person.
//!
//! **There may be more than one copy of a token,** because a used one is worth nothing, and may end the others:
//!
//! | Copies | What keeps them from doing harm |
//! | --- | --- |
//! | a server never heard the answer, or was gone before it stored it | whoever asks next has the token in doubt (`doubted_at`) |
//! | an answer waits for the database to be there | nobody else is asked about by this server meanwhile, and an answer that was overtaken by a later question brings a token in doubt (`note.rs`) |
//! | a backup was put back, or is looked into, made by a dump | the tables are others, or in another Postgres. It has no tokens any more, and asks about nobody before they sign in there (`watch.rs`) |
//! | a disk was put back, or the database to a point in time, or a failover lost the last moment | there is a gap in the watch, or another timeline, and all tokens are in doubt |
//! | a copy of the disk that runs beside the real one | nobody can see it. `docs/backup.md` says to start it without the key |
//! | two servers at an update | only one has the lock of the server, and each question is claimed in the database |
//!
//! **Nothing is counted, and nothing is concluded from somebody not being there.** Others sign in again, are deleted or
//! refused for reasons of their own, and none of that may turn "in doubt" into "gone". What happens to them can only
//! take evidence away. `tests/db/sso/asking/chance.rs` tries that with random people and accidents.
//!
//! **What looks the same as being let go**, and is undone by signing in: the person's token was deleted at the provider,
//! by themselves or an admin there; the provider lost it, as with a backup that was put back; it ends tokens when
//! somebody signs out, which it should not; or it ended the token for its own reasons in the very minutes in which the
//! person signed out.
//!
//! A token that no key of the server opens is kept and set aside (`closed_at`): the key may be missing for a while, as while
//! somebody changes it, and with it the token is as good as before.
//!
//! What cannot be found out keeps the person in: they are listed for admins as somebody who is not asked about, until
//! the provider knows them again or they sign in.
//!
//! **What an answer may overwrite,** when others have written while it was under way, is in `note.rs`.
//!
//! **What can meet whom.** An account is enabled, suspended or disabled by an admin. In each of the three:
//!
//! | What happens | enabled | suspended | disabled by an admin |
//! | --- | --- | --- | --- |
//! | they sign in at the provider | another token, and all begins anew; without one, see `distrust_token` | the same, and all of it is back | nothing: they are turned away |
//! | they sign in to the desktop app (`app.rs`), for a session or `again` | the same as of when the provider said it, which is minutes before the app comes: what was heard since stays. The newest token stands for all sessions of a person, and all of them end together | nothing before the app comes. Then all of it is back, unless they were let go after the provider said it | nothing |
//! | they connect their account, also from the app (`link`) | no session. The token waits with the question, and is kept with a yes | they cannot | they cannot |
//! | the provider knows them | goes on, with their name and groups of now | all of it is back | nobody asks; an answer under way changes only the token |
//! | it refuses them | the rule above; the last admin loses only the sessions from there | asked again after 45 minutes, later after 6 hours | an answer under way changes nothing |
//! | it says that a session of theirs is over | the sessions from there end, and they are asked about after some seconds | the same question | nothing |
//! | no answer, or a bad one | what a refusal began is over; if the token may be used up, the next refusal gives it up | the same; without a token only a sign-in or an admin brings them back | as for a refusal |
//! | an admin enables | nothing | enabled, and `distrust_token` | the same |
//! | an admin disables | links and reset links end | the same, and they do not come back by themselves | nothing |
//! | a reset link is used | the connection and the token go | the same, so it counts as disabled by an admin | the connection and the token go |
//! | they disconnect | the connection and the token go | they cannot | they cannot |
//! | the keeper of a link loses the page | it ends | it ends (`public/ends.rs`) | it has ended |
//! | a server starts again | whoever was being asked about is asked again after [`LEASE`], with the token in doubt | the same | nothing |
//! | a backup is put back | see the copies above | the same: without a token only a sign-in or an admin brings them back | nothing |
//! | the provider begins anew, or is another one | refused until they sign in; the tokens of another one are deleted | the same | nothing |
//!
//! **A crash.** A server says that it is asking before it does, in the database. If it is gone, the next one asks again
//! after [`LEASE`], which is within the time that a provider such as authentik still takes a used token.

mod answer;
mod due;
mod note;
mod overview;
mod refusal;
mod stored;
mod turn_away;
mod watch;

use std::fmt;
use std::time::Duration;

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::UserId;

use super::logout::CLOCK_SKEW;
use super::person::ProviderPerson;
use crate::DbError;
use due::AGAIN;

pub use answer::Heard;
pub use overview::AskedAbout;
pub use refusal::Refused;
pub use stored::{StoredToken, TokenWalk};
pub(super) use turn_away::{can_be_back, is_still_out, let_in_again, suspend};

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
    /// Of this question, so that what comes of it is not taken for what comes of a later one.
    question: Uuid,
    /// Whether the token may be good for nothing for another reason, so that a refusal says nothing about the person.
    is_doubtful: bool,
    /// Whether the refusal before this one can only be about the person. See the module.
    is_proven: bool,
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
    // What was heard since stays, and with it the token that is there.
    sqlx::query(
        "INSERT INTO sso_refresh_tokens AS t (issuer, subject, id, sealed, signed_in_at, given_at, began_at)
         VALUES ($1, $2, $3, $4, least(now(), $6), least(now(), $6), least(now(), $6, $5))
         ON CONFLICT (issuer, subject) DO UPDATE
            SET id = excluded.id, sealed = excluded.sealed, signed_in_at = excluded.signed_in_at,
                began_at = CASE WHEN $5::timestamptz IS NULL THEN t.began_at ELSE excluded.began_at END,
                given_at = excluded.given_at, accepted_at = NULL, accepted_age = NULL, asked_at = NULL, question = NULL, doubted_at = NULL, refused_at = NULL,
                last_refused_at = NULL, logged_out_at = NULL, called_at = NULL, next_at = NULL, closed_at = NULL
          WHERE greatest(t.signed_in_at, t.accepted_at) <= excluded.signed_in_at",
    )
    .bind(person.issuer)
    .bind(person.subject)
    .bind(Uuid::now_v7())
    .bind(token.as_bytes())
    .bind(person.logged_in_at.map(OffsetDateTime::from))
    .bind(person.said_at.map(OffsetDateTime::from))
    .execute(conn)
    .await?;
    Ok(())
}

/// Somebody else has a better word about the person than a refusal of the token that is there: they have signed in at the
/// provider since, or an admin of the server has enabled their account. The provider is asked with it at once. If it
/// takes it, all is as ever. If not, the token is given up and nothing happens to the person, as with one that may
/// have been used before (`doubted_at`). An answer that is under way is about the time before, and brings only its token.
pub(crate) async fn distrust_token(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE sso_refresh_tokens t
            SET doubted_at = now(), refused_at = NULL, last_refused_at = NULL, logged_out_at = NULL,
                called_at = now(), next_at = now()
           FROM identities i WHERE i.issuer = t.issuer AND i.subject = t.subject AND i.user_id = $1",
    )
    .bind(user.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// Asks about everybody at once, because the rules for their groups have changed. The server takes its time for that,
/// as always. Whoever was refused is left to those who find out why.
pub(super) async fn ask_about_everybody(
    conn: &mut PgConnection,
    issuer: &str,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE sso_refresh_tokens SET called_at = now(), next_at = least(next_at, now())
          WHERE issuer = $1 AND refused_at IS NULL",
    )
    .bind(issuer)
    .execute(conn)
    .await?;
    Ok(())
}

/// The provider has ended a session of these people, as it says in what it wrote at `issued_at`. It does so for somebody
/// who signs out, and also for somebody whom it deactivates. So they are asked about soon: in a moment and not at once,
/// because it may tell this server before it is done with that.
///
/// What it says is kept for whoever's token it had taken shortly before, and since then has not refused for longer than
/// a moment: it may come after the first refusal.
pub(super) async fn heard_of_a_logout(
    conn: &mut PgConnection,
    issuer: &str,
    subjects: &[&str],
    issued_at: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE sso_refresh_tokens
            SET called_at = now(),
                next_at = CASE WHEN refused_at IS NULL THEN least(next_at, now() + interval '5 seconds')
                               ELSE next_at END,
                logged_out_at = CASE WHEN coalesce(accepted_at, given_at) > now() - $4
                                      AND coalesce(accepted_at, given_at) < $3 + $5
                                      AND coalesce(refused_at > now() - $6, TRUE)
                                     THEN now() ELSE logged_out_at END
          WHERE issuer = $1 AND subject = ANY($2)",
    )
    .bind(issuer)
    .bind(subjects)
    .bind(issued_at)
    .bind(YOUNG)
    .bind(CLOCK_SKEW)
    .bind(AGAIN)
    .execute(conn)
    .await?;
    Ok(())
}
