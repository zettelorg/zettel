//! The provider refuses a token. The module above says when that is about the person.

use super::Asking;
use super::note::{Came, Noted};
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

fn judge(is_doubtful: bool, is_proven: bool) -> Verdict {
    match (is_doubtful, is_proven) {
        (true, _) => Verdict::GiveUp,
        (false, true) => Verdict::LetGo,
        (false, false) => Verdict::Wait,
    }
}

impl Db {
    /// The provider refused the token of whoever this is about.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn was_refused(&self, asking: &Asking) -> Result<Refused, DbError> {
        match judge(asking.is_doubtful, asking.is_proven) {
            Verdict::Wait => self.leave_open(asking).await,
            Verdict::GiveUp => {
                let is_given_up = self.give_token_up(asking).await?;
                Ok(if is_given_up {
                    Refused::GivenUp
                } else {
                    Refused::TooLate
                })
            }
            Verdict::LetGo => self.turn_away(asking).await,
        }
    }

    /// Writes down when it was refused first. If nobody shows meanwhile what it means, it is tried again now and then,
    /// for as long as it takes: the provider may have refused everybody, and be well again.
    async fn leave_open(&self, asking: &Asking) -> Result<Refused, DbError> {
        Ok(match self.note_alone(asking, Came::Refused).await? {
            Noted::Newest | Noted::TokenOnly => Refused::Open,
            Noted::TooLate => Refused::TooLate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_let_go_while_the_token_may_be_to_blame() {
        for is_proven in [false, true] {
            assert_eq!(judge(true, is_proven), Verdict::GiveUp);
        }
        assert_eq!(judge(false, false), Verdict::Wait);
        assert_eq!(judge(false, true), Verdict::LetGo);
    }
}
