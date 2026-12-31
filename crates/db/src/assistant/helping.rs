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
    /// Lets somebody have help with the text of a page that they can change, and takes what that can take of the day.
    ///
    /// `about_to_send` is given how much the model reads at once, if that is known, and says about how many tokens the call
    /// sends. There is one call for it, so this is its go-ahead: give it to [`Db::settle_ai_usage`] afterwards.
    ///
    /// # Errors
    ///
    /// [`Refusal::SPACE_CLOSED_TO_ASSISTANT`]; what [`Db::text_to_change`] refuses, if the page is another one by now;
    /// `forbidden` for a guest and for whoever is not a person at a browser. Otherwise fails if a query fails.
    pub async fn begin_text_help(
        &self,
        page: &PageAccess,
        about_to_send: impl Fn(Option<u32>) -> u32 + Send + Sync,
    ) -> Result<Result<(Helping, Box<MaySend>), NotBegun>, DbError> {
        retry(|| self.begin_text_help_once(page, &about_to_send)).await
    }

    async fn begin_text_help_once(
        &self,
        page: &PageAccess,
        about_to_send: &(impl Fn(Option<u32>) -> u32 + Send + Sync),
    ) -> Result<Result<(Helping, Box<MaySend>), NotBegun>, DbError> {
        let (scope, page) = (page.scope(), page.page_id());
        own(scope)?;
        if self.ai == Offered::Off {
            return Ok(Err(NotBegun::Off));
        }
        let mut tx = self.write_in(scope).await?;
        own(tx.scope())?;
        let (workspace, person) = (scope.workspace_id(), scope.user_id());
        let (used, agreed_at) = match assistant_for(tx.conn(), workspace, person).await? {
            AssistantFor::Off | AssistantFor::NotForGuests => return Ok(Err(NotBegun::Off)),
            AssistantFor::NotAgreed { .. } => return Ok(Err(NotBegun::NotAgreed)),
            AssistantFor::Agreed { used, at } => (used, at),
        };
        may_go(&mut tx, scope, page).await?;
        let context = context_of(tx.conn(), &used).await?;
        let helping = Helping {
            scope: scope.beforehand(),
            page,
            used,
            agreed_at,
            context_tokens: context,
        };
        let under = helping.under();
        let to = match under.way(&mut tx).await? {
            Ok(to) => to,
            Err(over) => return Ok(Err(over.into())),
        };
        let nothing_else = HandedOut::default();
        let taking = about_to_send(context);
        let may = match under.take(&mut tx, (to, nothing_else), taking).await? {
            Ok(may) => may,
            Err(over) => return Ok(Err(over.into())),
        };
        tx.commit().await?;
        Ok(Ok((helping, Box::new(may))))
    }

    /// Why this help must not go on, or `None` while it may: for the time in which the provider writes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn is_text_help_over(
        &self,
        helping: &Helping,
    ) -> Result<Option<AiTurnFailure>, DbError> {
        if self.ai == Offered::Off {
            return Ok(Some(AiTurnFailure::SwitchedOff));
        }
        retry(|| async {
            let mut tx = match self.signed_in(&helping.scope).await? {
                Ok(tx) => tx,
                Err(over) => return Ok(Some(why(over))),
            };
            if let Err(over) = helping.under().still_holds(&mut tx).await? {
                return Ok(Some(why(over)));
            }
            match may_go(&mut tx, &helping.scope, helping.page).await {
                Ok(()) => Ok(None),
                Err(DbError::Refused(_)) => Ok(Some(AiTurnFailure::SwitchedOff)),
                Err(error) => Err(error),
            }
        })
        .await
    }
}

fn why(over: Over) -> AiTurnFailure {
    match over {
        Over::End(TurnEnd::Failed { why }) => why,
        // They have left the workspace. No other end is one of somebody who only looks.
        Over::NotThere
        | Over::End(
            TurnEnd::Done
            | TurnEnd::Stopped
            | TurnEnd::CutOff
            | TurnEnd::Declined
            | TurnEnd::OverLimit { .. }
            | TurnEnd::Interrupted,
        ) => AiTurnFailure::SwitchedOff,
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
