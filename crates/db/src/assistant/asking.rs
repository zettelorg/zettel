//! What is asked before every call to a provider, for a question that is being answered.
//!
//! A turn takes minutes, and calls the provider several times. Between two calls the assistant can be switched
//! off, the person can sign out or take their agreement back, a space can be closed to the assistant, a page
//! can be shared away or put in the trash, and an admin of the server can send the connection elsewhere. So one
//! transaction under the lock of the workspace asks all of it each time, and hands out one value ([`MaySend`]):
//! what may go to the provider now, and where. Whatever sends something sends what the last one says to where
//! the last one says, and nothing that it has kept from before.
//!
//! What of the conversation goes along is decided in `rests.rs`. No result of a tool is ever stored, so none is
//! sent again: the model looks things up anew, as the assistant may then.

use sqlx::PgConnection;
use zettel_api::{
    AiAddress, AiConnectionId, AiModelName, AiProvider, AiTurnFailure, Offered, PageId, Timestamp,
};

use super::connections::connection_of;
use super::end::TurnEnd;
use super::rests::{Earlier, HandedOut, hand_out};
use super::sealed::SealedKey;
use super::turns::{RunningTurn, is_running};
use super::usage::{Reservation, reserve};
use super::workspace::{AssistantFor, AssistantInUse, assistant_for};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// Where one call to a provider goes: the connection as it was stored at the moment that the call was decided
/// about. Only `Under::way` makes one, so there is no address to send to that was not decided
/// about.
#[derive(Debug, Clone)]
pub struct Destination {
    connection: AiConnectionId,
    provider: AiProvider,
    address: AiAddress,
    origin: AiAddress,
    key: Option<SealedKey>,
    model: AiModelName,
}

impl Destination {
    #[must_use]
    pub fn connection(&self) -> AiConnectionId {
        self.connection
    }

    /// How the provider is spoken to.
    #[must_use]
    pub fn provider(&self) -> AiProvider {
        self.provider
    }

    /// It begins with [`Destination::origin`].
    #[must_use]
    pub fn address(&self) -> &AiAddress {
        &self.address
    }

    /// What the person has agreed to, and what the key is for.
    #[must_use]
    pub fn origin(&self) -> &AiAddress {
        &self.origin
    }

    /// The key as the server has sealed it, if the connection has one.
    #[must_use]
    pub fn key(&self) -> Option<&SealedKey> {
        self.key.as_ref()
    }

    #[must_use]
    pub fn model(&self) -> &AiModelName {
        &self.model
    }
}

/// The go-ahead for one call to a provider: what may go in it, and where it goes. Nothing else may, and
/// nowhere else. Only [`Db::go_on_with_ai_turn`] and [`Db::go_on_with_text_help`] give one, for a person who has asked, who has agreed to that
/// address, on a server whose admin has AI turned on. So whoever has one has all of that.
#[derive(Debug)]
pub struct MaySend {
    earlier: Vec<Earlier>,
    left_out: u32,
    from_before: Vec<(u32, PageId)>,
    gone: Vec<PageId>,
    to: Destination,
    /// What the call has taken of the day.
    pub(super) reserved: Reservation,
}

impl MaySend {
    /// The questions and answers of this conversation that go along, the oldest first.
    #[must_use]
    pub fn earlier(&self) -> &[Earlier] {
        &self.earlier
    }

    /// How many of the last answers are not among them, because something that they rest on is not there for
    /// the assistant any more, or because they went elsewhere.
    #[must_use]
    pub fn left_out(&self) -> u32 {
        self.left_out
    }

    /// The pages that the turn rests on through [`MaySend::earlier`], with their numbers in the conversation:
    /// an answer may name them as it names those that the model was given in the turn.
    #[must_use]
    pub fn from_before(&self) -> &[(u32, PageId)] {
        &self.from_before
    }

    /// The pages that the turn rests on and that are not there for the assistant any more. Nothing that the
    /// model was given of them in this turn may go again. One that the model was given nothing of was the
    /// page of an earlier answer that went along before: nothing that the model wrote since may go again.
    #[must_use]
    pub fn gone(&self) -> &[PageId] {
        &self.gone
    }

    #[must_use]
    pub fn to(&self) -> &Destination {
        &self.to
    }
}

/// Under what something of a person goes to a provider: who they are, what the workspace used when they asked, and when
/// they had agreed to that. All of it is asked again before each call, whatever the call is for.
#[derive(Debug, Clone, Copy)]
pub(super) struct Under<'a> {
    pub(super) scope: &'a Scope,
    pub(super) used: &'a AssistantInUse,
    pub(super) agreed_at: Timestamp,
}

impl Under<'_> {
    /// Where a call goes at this moment, if everything is as it was when the person asked. Nobody changes the
    /// connection before the transaction ends.
    pub(super) async fn way(
        &self,
        tx: &mut WorkspaceTx,
    ) -> Result<Result<Destination, Over>, DbError> {
        let connection = self.used.choice.connection_id;
        if !hold(tx.conn(), connection).await? {
            return Ok(Err(failed(AiTurnFailure::SwitchedOff)));
        }
        if let Err(over) = self.still_holds(tx).await? {
            return Ok(Err(over));
        }
        let Some(to) = connection_of(tx.conn(), connection).await? else {
            return Ok(Err(failed(AiTurnFailure::SwitchedOff)));
        };
        Ok(Ok(Destination {
            connection,
            provider: to.provider,
            address: to.address,
            origin: to.origin,
            key: to.key,
            model: self.used.choice.model.clone(),
        }))
    }

    /// Takes so many tokens of the day for one call. This is the one way to a [`MaySend`]: `to` is what
    /// [`Under::way`] has said in this transaction, and the one who commits hands it out.
    pub(super) async fn take(
        &self,
        tx: &mut WorkspaceTx,
        (to, handed): (Destination, HandedOut),
        tokens: u32,
    ) -> Result<Result<MaySend, Over>, DbError> {
        let by = (self.scope.workspace_id(), self.scope.user_id());
        let reserved = match reserve(tx.conn(), by, to.connection, tokens).await? {
            None => return Ok(Err(failed(AiTurnFailure::SwitchedOff))),
            Some(Err(no_room)) => return Ok(Err(Over::End(no_room.into()))),
            Some(Ok(reserved)) => reserved,
        };
        Ok(Ok(MaySend {
            earlier: handed.earlier,
            left_out: handed.left_out,
            from_before: handed.from_before,
            gone: handed.gone,
            to,
            reserved,
        }))
    }

    /// Whether the assistant is for this person what it was when they asked: they are a full member who has agreed, and
    /// the connection, its address, the model and the agreement are the same.
    pub(super) async fn still_holds(
        &self,
        tx: &mut WorkspaceTx,
    ) -> Result<Result<(), Over>, DbError> {
        let (workspace, person) = (self.scope.workspace_id(), self.scope.user_id());
        let (used, at) = match assistant_for(tx.conn(), workspace, person).await? {
            AssistantFor::Off | AssistantFor::NotForGuests => {
                return Ok(Err(failed(AiTurnFailure::SwitchedOff)));
            }
            AssistantFor::NotAgreed { .. } => return Ok(Err(failed(AiTurnFailure::NotAgreed))),
            AssistantFor::Agreed { used, at } => (used, at),
        };
        // It began for one address, one model and one agreement. Another one of any is another question.
        if used != *self.used {
            return Ok(Err(failed(AiTurnFailure::SwitchedOff)));
        }
        if at != self.agreed_at {
            return Ok(Err(failed(AiTurnFailure::NotAgreed)));
        }
        Ok(Ok(()))
    }
}

/// Whether a turn may call the provider once more.
#[derive(Debug)]
pub enum GoOn {
    /// It may. Give this to [`Db::settle_ai_usage`] after the call.
    Send(Box<MaySend>),
    /// It ends here, and this is why.
    End(TurnEnd),
    /// It is not running any more: its conversation was deleted. There is nothing to end.
    NotThere,
}

/// Why a turn does not go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// It ends here, and this is why.
    End(TurnEnd),
    /// It is not running any more: its conversation was deleted. There is nothing to end.
    NotThere,
}

impl From<Over> for GoOn {
    fn from(over: Over) -> Self {
        match over {
            Over::End(end) => Self::End(end),
            Over::NotThere => Self::NotThere,
        }
    }
}

pub(super) const fn failed(why: AiTurnFailure) -> Over {
    Over::End(TurnEnd::Failed { why })
}

/// Keeps whoever changes the connection `id` waiting until this transaction ends. Whatever the transaction
/// reads of the connection after this is one state of it: where it goes, what the person agreed to, and the
/// key. `false` if the connection is gone.
async fn hold(conn: &mut PgConnection, id: AiConnectionId) -> Result<bool, DbError> {
    let held: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM ai_connections WHERE id = $1 FOR SHARE")
            .bind(id.0)
            .fetch_optional(conn)
            .await?;
    Ok(held.is_some())
}

impl Db {
    /// Asks whether `turn` may call the provider once more, and what may go in that call and where. Ask before
    /// every call, and send only what this one says: see the module.
    ///
    /// `about_to_send` says about how many tokens the call sends, the earlier answers that it is given
    /// included. Nobody knows which of them go along before this has asked, so it is asked here, and the call
    /// takes that much of the day.
    ///
    /// It holds no connection when it returns. What it says is true for that moment, and the call that
    /// follows takes longer: that is as near as anything gets that waits for somebody else's computer.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. That the person is signed out, a guest by now or gone is no error: the turn
    /// ends, and [`GoOn::End`] says why.
    pub async fn go_on_with_ai_turn(
        &self,
        turn: &RunningTurn,
        about_to_send: impl Fn(&[Earlier]) -> u32 + Send + Sync,
    ) -> Result<GoOn, DbError> {
        retry(|| self.go_on_with_ai_turn_once(turn, &about_to_send)).await
    }

    async fn go_on_with_ai_turn_once(
        &self,
        turn: &RunningTurn,
        about_to_send: &(impl Fn(&[Earlier]) -> u32 + Send + Sync),
    ) -> Result<GoOn, DbError> {
        // The person agrees below, and the server here: there is no go-ahead without both.
        if self.ai == Offered::Off {
            return Ok(failed(AiTurnFailure::SwitchedOff).into());
        }
        let mut tx = match self.running(turn).await? {
            Ok(tx) => tx,
            Err(over) => return Ok(over.into()),
        };
        let under = turn.under();
        let to = match under.way(&mut tx).await? {
            Ok(to) => to,
            Err(over) => return Ok(over.into()),
        };
        let handed = hand_out(&mut tx, turn).await?;
        let taking = about_to_send(&handed.earlier);
        let may = match under.take(&mut tx, (to, handed), taking).await? {
            Ok(may) => may,
            Err(over) => return Ok(over.into()),
        };
        tx.commit().await?;
        Ok(GoOn::Send(Box::new(may)))
    }

    /// Whether `turn` has ended meanwhile for a reason that is not its own: its person is signed out, the
    /// assistant is switched off or goes elsewhere, the agreement is taken back. `None` while it may go on.
    /// For the time in which a provider is writing, which can be minutes. Nothing is stored by it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn is_ai_turn_over(&self, turn: &RunningTurn) -> Result<Option<Over>, DbError> {
        if self.ai == Offered::Off {
            return Ok(Some(failed(AiTurnFailure::SwitchedOff)));
        }
        retry(|| async {
            let mut tx = match self.running(turn).await? {
                Ok(tx) => tx,
                Err(over) => return Ok(Some(over)),
            };
            Ok(turn.under().still_holds(&mut tx).await?.err())
        })
        .await
    }

    /// The transaction in which a turn is looked at, under the lock of its workspace, if its person is signed
    /// in and the turn is running.
    async fn running(&self, turn: &RunningTurn) -> Result<Result<WorkspaceTx, Over>, DbError> {
        let mut tx = match self.signed_in(&turn.scope).await? {
            Ok(tx) => tx,
            Err(over) => return Ok(Err(over)),
        };
        if !is_running(tx.conn(), turn).await? {
            return Ok(Err(Over::NotThere));
        }
        Ok(Ok(tx))
    }

    /// A transaction under the lock of the workspace of whoever asked, if they are signed in still.
    pub(super) async fn signed_in(
        &self,
        scope: &Scope,
    ) -> Result<Result<WorkspaceTx, Over>, DbError> {
        match self.write_in(scope).await {
            Err(DbError::Refused(Refusal::SIGN_IN_FIRST)) => {
                Ok(Err(failed(AiTurnFailure::SignedOut)))
            }
            // Whoever has left has no conversation any more either: the turn went with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => Ok(Err(Over::NotThere)),
            tx => Ok(Ok(tx?)),
        }
    }
}
