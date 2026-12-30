//! Writing down what came of a question. All that is stored of an answer goes through here.
//!
//! **An answer is true as of a moment, and it overwrites only what is older than that.** While a question is under way,
//! others write to the same row: the person signs in, the provider says that their session is over, an admin enables the
//! account, a rule changes, or a server gives the question up and asks once more. Each of those has its time in the row
//! (`doubted_at`, `logged_out_at`, `called_at`, `last_refused_at`), so the statement below can tell.
//!
//! - That the provider **knew** somebody is true as of when the question began. Its answer may have waited for long.
//! - That it **refused** them is written down as of now, the latest that it can have been.
//!
//! So a refusal is shown to be about somebody only by a question about somebody else that began after it.

use std::time::Duration;

use sqlx::PgConnection;

use super::{Asking, SealedRefreshToken};
use crate::DbError;

/// What came of it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Came<'a> {
    /// The provider knew them, and gave this for the next time, if it gave anything.
    Known(Option<&'a SealedRefreshToken>),
    /// It took the token, and said something that cannot be used. Without a token for the next time, the one that it took
    /// may be used up.
    Unusable(Option<&'a SealedRefreshToken>),
    Refused,
    /// It did not get the token.
    NotAsked,
    /// It got the token, and nobody knows what it answered.
    Unheard,
}

/// What an answer means for the row.
struct Meaning<'a> {
    /// The token was taken, so this is about another one from now on. Also an answer that somebody has overtaken with a
    /// later question is stored then: nobody else has what it brought.
    is_taken: bool,
    next: Option<&'a SealedRefreshToken>,
    is_known: bool,
    is_refused: bool,
    /// The token that is there may be good for nothing now.
    is_doubted: bool,
    /// When to ask again, if not as usual, and if not somebody has called for it meanwhile.
    again: Option<Duration>,
    /// The same, if the token was in doubt before.
    again_in_doubt: Option<Duration>,
}

const SOON: Duration = Duration::from_secs(5);
const MINUTE: Duration = Duration::from_secs(60);

impl<'a> Came<'a> {
    fn meaning(self) -> Meaning<'a> {
        let nothing = Meaning {
            is_taken: false,
            next: None,
            is_known: false,
            is_refused: false,
            is_doubted: false,
            again: None,
            again_in_doubt: None,
        };
        let after = |again, again_in_doubt| Meaning {
            again: Some(again),
            again_in_doubt: Some(again_in_doubt),
            ..nothing
        };
        match self {
            Self::Known(next) => Meaning {
                is_taken: true,
                next,
                is_known: true,
                ..nothing
            },
            Self::Unusable(next) => Meaning {
                is_taken: true,
                next,
                is_doubted: next.is_none(),
                ..after(5 * MINUTE, 5 * MINUTE)
            },
            Self::Refused => Meaning {
                is_refused: true,
                ..after(45 * MINUTE, 45 * MINUTE)
            },
            Self::NotAsked => after(MINUTE, MINUTE),
            Self::Unheard => Meaning {
                is_doubted: true,
                ..after(SOON, MINUTE)
            },
        }
    }
}

/// How an answer stands to what is in the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Noted {
    /// Nothing about the person is newer.
    Newest,
    /// Only the token was stored that came with it. Somebody has a newer word about the person.
    TokenOnly,
    /// Nothing was stored: it is stored already, or there is another token, or somebody has asked with it once more, or an
    /// admin or a sign-in has outweighed a refusal.
    TooLate,
}

/// When the question began. Of one that was overtaken nobody knows, so all that is in the row is newer.
macro_rules! began {
    () => {
        "CASE WHEN t.question = $4 THEN t.asked_at ELSE coalesce(t.accepted_at, t.given_at) END"
    };
}

/// See the module.
pub(super) async fn note(
    conn: &mut PgConnection,
    asking: &Asking,
    came: Came<'_>,
) -> Result<Noted, DbError> {
    let meaning = came.meaning();
    let is_newest: Option<bool> = sqlx::query_scalar(concat!(
        "UPDATE sso_refresh_tokens t
            SET id = CASE WHEN $5 THEN gen_random_uuid() ELSE t.id END,
                sealed = coalesce($6, t.sealed),
                given_at = CASE WHEN $6::bytea IS NULL THEN t.given_at ELSE ",
        began!(),
        " END,
                accepted_at = CASE WHEN $7 THEN ",
        began!(),
        " ELSE t.accepted_at END,
                accepted_age = CASE WHEN $7 THEN greatest(t.accepted_age, ",
        began!(),
        " - t.given_at) ELSE t.accepted_age END,
                asked_at = NULL,
                refused_at = CASE WHEN $8 THEN coalesce(t.refused_at, now())
                                  WHEN t.last_refused_at > ",
        began!(),
        " THEN t.refused_at END,
                last_refused_at = CASE WHEN $8 THEN now() WHEN t.last_refused_at > ",
        began!(),
        " THEN t.last_refused_at END,
                doubted_at = CASE WHEN $9 THEN now() WHEN $7 AND t.doubted_at <= ",
        began!(),
        " THEN NULL ELSE t.doubted_at END,
                logged_out_at = CASE WHEN $7 AND t.logged_out_at <= ",
        began!(),
        " THEN NULL ELSE t.logged_out_at END,
                next_at = CASE WHEN t.called_at > ",
        began!(),
        " THEN t.next_at
                               WHEN $8 AND t.refused_at < now() - interval '1 day' THEN now() + interval '6 hours'
                               WHEN t.doubted_at IS NOT NULL THEN now() + $11 ELSE now() + $10 END
          WHERE t.issuer = $1 AND t.subject = $2 AND t.id = $3
            AND (t.question = $4 AND t.asked_at IS NOT NULL OR $5)
            AND NOT ($8 AND coalesce(t.doubted_at > ",
        began!(),
        ", FALSE))
         RETURNING t.doubted_at IS NULL",
    ))
    .bind(&asking.issuer)
    .bind(&asking.subject)
    .bind(asking.id)
    .bind(asking.question)
    .bind(meaning.is_taken)
    .bind(meaning.next.map(SealedRefreshToken::as_bytes))
    .bind(meaning.is_known)
    .bind(meaning.is_refused)
    .bind(meaning.is_doubted)
    .bind(meaning.again)
    .bind(meaning.again_in_doubt)
    .fetch_optional(conn)
    .await?;
    Ok(match is_newest {
        Some(true) => Noted::Newest,
        Some(false) => Noted::TokenOnly,
        None => Noted::TooLate,
    })
}
