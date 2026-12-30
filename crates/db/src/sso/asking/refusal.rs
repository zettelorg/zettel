//! The provider refuses a token. The module above says when that is about the person.

use super::{Asking, Doubt};
use crate::{Db, DbError};

/// What came of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It can still be the token or the provider. Others are asked about first.
    Open,
    /// The token may have been used before. It is given up, and nothing happened to them.
    GivenUp,
    /// The provider has let the person go. Their account is suspended.
    Suspended,
    /// The same, but nobody else is an admin of this server. Only the sessions that began at the provider ended.
    LastAdmin,
    /// They have signed in since, or are not connected any more.
    TooLate,
}

/// What a refusal leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Wait,
    GiveUp,
    LetGo,
}

fn judge(doubt: Option<Doubt>, is_proven: bool) -> Verdict {
    match (doubt, is_proven) {
        (Some(Doubt::MaybeUsed | Doubt::FromABackup), _) => Verdict::GiveUp,
        (None, true) => Verdict::LetGo,
        (None, false) => Verdict::Wait,
    }
}

impl Db {
    /// The provider refused the token of whoever this is about.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn was_refused(&self, asking: &Asking) -> Result<Refused, DbError> {
        match judge(asking.doubt, asking.is_proven) {
            Verdict::Wait => self.leave_open(asking).await,
            Verdict::GiveUp => {
                self.give_token_up(asking).await?;
                Ok(Refused::GivenUp)
            }
            Verdict::LetGo => self.turn_away(asking).await,
        }
    }

    /// Writes down when it was refused first. If nobody shows meanwhile what it means, it is tried again now and then,
    /// for as long as it takes: the provider may have refused everybody, and be well again.
    async fn leave_open(&self, asking: &Asking) -> Result<Refused, DbError> {
        let noted = sqlx::query(
            "UPDATE sso_refresh_tokens
                SET asked_at = NULL, refused_at = coalesce(refused_at, now()), last_refused_at = now(),
                    next_at = now() + CASE WHEN refused_at < now() - interval '1 day' THEN interval '6 hours'
                                           ELSE interval '45 minutes' END
              WHERE issuer = $1 AND subject = $2 AND id = $3",
        )
        .bind(&asking.issuer)
        .bind(&asking.subject)
        .bind(asking.id)
        .execute(&self.pool)
        .await?;
        Ok(if noted.rows_affected() == 1 {
            Refused::Open
        } else {
            Refused::TooLate
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_let_go_while_the_token_may_be_to_blame() {
        for doubt in [Doubt::MaybeUsed, Doubt::FromABackup] {
            for is_proven in [false, true] {
                assert_eq!(judge(Some(doubt), is_proven), Verdict::GiveUp);
            }
        }
        assert_eq!(judge(None, false), Verdict::Wait);
        assert_eq!(judge(None, true), Verdict::LetGo);
    }
}
