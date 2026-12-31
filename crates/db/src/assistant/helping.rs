//! Help with the text of a page: who may ask for it, and the go-ahead for the one call that it takes.
//!
//! The text comes from whoever asks, who has it open, and nothing of it is stored, neither the question nor what comes of
//! it. What is asked here is whether it may go anywhere: by the same rules as a question to the assistant and in the same
//! code ([`Under`]), and about the page as well. The person can change it, and it is in a space that is open to the
//! assistant: whoever has closed a space has said that nothing of it goes to a provider.

use zettel_api::{AccessLevel, AiTurnFailure, ApiErrorCode, Offered, PageId, Timestamp};

use super::asking::{MaySend, Over, Under};
use super::conversations::own;
use super::end::TurnEnd;
use super::rests::{HandedOut, is_there_now};
use super::turns::{NotBegun, context_of};
use super::usage::room_for;
use super::workspace::{AssistantFor, AssistantInUse, assistant_for};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageAccess, Refusal, Scope};

impl Refusal {
    /// For help with a text that needs more than a day has, whichever day it is.
    pub const LIMIT_TOO_SMALL: Self = Self::new(
        ApiErrorCode::Conflict,
        "this needs more than there is for a whole day: mark less, or have an admin of the server raise the limit",
    );

    /// For help with a page that is in a space which is closed to the assistant.
    pub const SPACE_CLOSED_TO_ASSISTANT: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this page is in a space that is closed to the assistant",
    );
}

/// Help that somebody has asked for, while a provider works on it. Only [`Db::begin_text_help`] makes one.
#[derive(Debug)]
pub struct Helping {
    scope: Scope,
    page: PageId,
    used: AssistantInUse,
    agreed_at: Timestamp,
    context_tokens: Option<u32>,
}

impl Helping {
    /// How much the model reads at once, in tokens. `None` if nobody knows.
    #[must_use]
    pub fn context_tokens(&self) -> Option<u32> {
        self.context_tokens
    }

    fn under(&self) -> Under<'_> {
        Under {
            scope: &self.scope,
            used: &self.used,
            agreed_at: self.agreed_at,
        }
    }
}

/// Whether the text of this page may go to the provider now, for the person whose transaction it is.
async fn may_go(tx: &mut WorkspaceTx, scope: &Scope, page: PageId) -> Result<(), DbError> {
    tx.live_page(page, AccessLevel::Edit).await?;
    let is_open = is_there_now(tx.conn(), (scope.workspace_id(), scope.user_id()), page).await?;
    if is_open {
        return Ok(());
    }
    Err(Refusal::SPACE_CLOSED_TO_ASSISTANT.into())
}

impl Db {
    /// Lets somebody have help with the text of a page that they can change. Nothing of the day is taken by it: before the
    /// text goes anywhere, [`Db::go_on_with_text_help`] has to be asked.
    ///
    /// `about_to_send` is given how much the model reads at once, if that is known, and says about how many tokens the call
    /// sends. What does not fit into the day is refused here already, so that nobody waits for that.
    ///
    /// # Errors
    ///
    /// [`Refusal::SPACE_CLOSED_TO_ASSISTANT`]; what [`Db::text_to_change`] refuses, if the page is another one by now;
    /// `forbidden` for a guest and for whoever is not a person at a browser. Otherwise fails if a query fails.
    pub async fn begin_text_help(
        &self,
        page: &PageAccess,
        about_to_send: impl Fn(Option<u32>) -> u32 + Send + Sync,
    ) -> Result<Result<Helping, NotBegun>, DbError> {
        retry(|| self.begin_text_help_once(page, &about_to_send)).await
    }

    async fn begin_text_help_once(
        &self,
        page: &PageAccess,
        about_to_send: &(impl Fn(Option<u32>) -> u32 + Send + Sync),
    ) -> Result<Result<Helping, NotBegun>, DbError> {
        let (scope, page) = (page.scope(), page.page_id());
        own(scope)?;
        if self.ai == Offered::Off {
            return Ok(Err(NotBegun::Off));
        }
        let mut tx = self.write_in(scope).await?;
        own(tx.scope())?;
        let by = (scope.workspace_id(), scope.user_id());
        let (used, agreed_at) = match assistant_for(tx.conn(), by.0, by.1).await? {
            AssistantFor::Off | AssistantFor::NotForGuests => return Ok(Err(NotBegun::Off)),
            AssistantFor::NotAgreed { .. } => return Ok(Err(NotBegun::NotAgreed)),
            AssistantFor::Agreed { used, at } => (used, at),
        };
        may_go(&mut tx, scope, page).await?;
        let context_tokens = context_of(tx.conn(), &used).await?;
        let taking = about_to_send(context_tokens);
        match room_for(tx.conn(), by, used.choice.connection_id, taking).await? {
            Some(Ok(())) => {}
            Some(Err(no_room)) => return Ok(Err(Over::End(no_room.into()).into())),
            None => return Ok(Err(NotBegun::Off)),
        }
        tx.commit().await?;
        Ok(Ok(Helping {
            scope: scope.beforehand(),
            page,
            used,
            agreed_at,
            context_tokens,
        }))
    }

    /// The go-ahead for the one call of this help, which takes so many tokens of the day. Ask when the call can be made
    /// at once, and not before something else that takes a while: what it says is true for that moment. Give it to
    /// [`Db::settle_ai_usage`] afterwards.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. That something does not hold any more is no error: then this help ends.
    pub async fn go_on_with_text_help(
        &self,
        helping: &Helping,
        about_to_send: u32,
    ) -> Result<Result<Box<MaySend>, TurnEnd>, DbError> {
        retry(|| async {
            let mut tx = match self.helping(helping).await? {
                Ok(tx) => tx,
                Err(end) => return Ok(Err(end)),
            };
            let under = helping.under();
            let to = match under.way(&mut tx).await? {
                Ok(to) => to,
                Err(over) => return Ok(Err(end_of(over))),
            };
            let nothing_else = HandedOut::default();
            let taken = under.take(&mut tx, (to, nothing_else), about_to_send);
            let may = match taken.await? {
                Ok(may) => may,
                Err(over) => return Ok(Err(end_of(over))),
            };
            tx.commit().await?;
            Ok(Ok(Box::new(may)))
        })
        .await
    }

    /// Why this help must not go on, or `None` while it may: for the time in which the provider writes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn is_text_help_over(&self, helping: &Helping) -> Result<Option<TurnEnd>, DbError> {
        retry(|| async { Ok(self.helping(helping).await?.err()) }).await
    }

    /// The transaction in which this help is looked at, if all that it rests on is as it was when it began.
    async fn helping(&self, helping: &Helping) -> Result<Result<WorkspaceTx, TurnEnd>, DbError> {
        if self.ai == Offered::Off {
            return Ok(Err(SWITCHED_OFF));
        }
        let mut tx = match self.signed_in(&helping.scope).await? {
            Ok(tx) => tx,
            Err(over) => return Ok(Err(end_of(over))),
        };
        if let Err(over) = helping.under().still_holds(&mut tx).await? {
            return Ok(Err(end_of(over)));
        }
        match may_go(&mut tx, &helping.scope, helping.page).await {
            Ok(()) => Ok(Ok(tx)),
            Err(DbError::Refused(_)) => Ok(Err(SWITCHED_OFF)),
            Err(error) => Err(error),
        }
    }
}

const SWITCHED_OFF: TurnEnd = TurnEnd::Failed {
    why: AiTurnFailure::SwitchedOff,
};

fn end_of(over: Over) -> TurnEnd {
    match over {
        Over::End(end) => end,
        // They have left the workspace.
        Over::NotThere => SWITCHED_OFF,
    }
}

impl From<Over> for NotBegun {
    fn from(over: Over) -> Self {
        match over {
            Over::End(TurnEnd::OverLimit { resets_at, limit }) => {
                Self::OverLimit { resets_at, limit }
            }
            Over::End(TurnEnd::Failed {
                why: AiTurnFailure::LimitTooSmall,
            }) => Self::LimitTooSmall,
            Over::End(TurnEnd::Failed {
                why: AiTurnFailure::NotAgreed,
            }) => Self::NotAgreed,
            Over::End(
                TurnEnd::Failed { .. }
                | TurnEnd::Done
                | TurnEnd::Stopped
                | TurnEnd::CutOff
                | TurnEnd::Declined
                | TurnEnd::Interrupted,
            )
            | Over::NotThere => Self::Off,
        }
    }
}
