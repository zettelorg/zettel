//! What is asked before every call to a provider, for a question that is being answered.
//!
//! A turn takes minutes, and calls the provider several times. Between two calls the assistant can be switched
//! off, the person can sign out or take their agreement back, a space can be closed to the assistant and a page
//! can be shared away or put in the trash. So one transaction under the lock of the workspace asks all of it
//! each time, and hands out what may go to the provider now ([`MaySend`]). Whatever sends something sends
//! what the last one handed out, and nothing that it has kept from before.
//!
//! # What of earlier answers goes again
//!
//! An answer says what was on the pages that the model read for it. It goes to a provider again only if
//!
//! - it went to the same address before, and under the agreement that still stands: one that was taken back
//!   and given again is another one, and
//! - every page that it rests on (`ai_sources`) is there for the assistant of this person right now: readable
//!   for them, in a space that is open to it, and not in the trash.
//!
//! Otherwise the question and its answer are left out, and [`MaySend::left_out`] says how many were. No result of
//! a tool is ever stored, so none is sent again: the model looks things up anew, as the assistant may then.

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AiQuestion, AiTurnFailure, PageId};

use super::stored::AnswerText;
use super::turns::{RunningTurn, TurnEnd, is_running};
use super::usage::{Reservation, Room, reserve, room};
use super::workspace::{AssistantFor, assistant_for};
use crate::access::{as_assistant_of, readable_cte};
use crate::codec::decode;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal};

/// How many earlier questions of a conversation are looked at. Older ones are not sent again.
const MOST_EARLIER: i64 = 50;

/// Whether the page `$id` is there for the assistant, in a statement that begins with [`readable_cte`] and is
/// asked [`as_assistant_of`] somebody.
macro_rules! is_there {
    ($id:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM pages p
                      WHERE p.workspace_id = $1 AND p.id = ",
            $id,
            " AND p.trashed_at IS NULL
                        AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE)"
        )
    };
}

/// A question and its answer from before, which may go to the provider again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    pub question: AiQuestion,
    pub answer: AnswerText,
}

/// What may go to the provider in the call that follows, and nothing else may.
#[derive(Debug)]
pub struct MaySend {
    /// From this conversation, the oldest first.
    pub earlier: Vec<Earlier>,
    /// How many of the last answers are not among them, because something that they rest on is not there for
    /// the assistant any more, or because they went elsewhere.
    pub left_out: u32,
    /// The pages of this turn that are not there for the assistant any more. Nothing that the model was given
    /// of them may go again.
    pub gone: Vec<PageId>,
    /// What the call has taken of the day. Settle it afterwards.
    pub reserved: Reservation,
}

/// Whether a turn may call the provider once more.
#[derive(Debug)]
pub enum GoOn {
    Send(MaySend),
    /// It ends here, and this is why.
    End(TurnEnd),
    /// It is not running any more: its conversation was deleted. There is nothing to end.
    NotThere,
}

const fn failed(why: AiTurnFailure) -> GoOn {
    GoOn::End(TurnEnd::Failed { why })
}

#[derive(sqlx::FromRow)]
struct EarlierRow {
    question: Option<String>,
    answer: Option<String>,
}

/// The last answers of the conversation before `turn`: with their text if they may go again, without if not.
async fn earlier(tx: &mut WorkspaceTx, turn: &RunningTurn) -> Result<Vec<EarlierRow>, DbError> {
    let (workspace, person) = (turn.scope.workspace_id(), turn.scope.user_id());
    let rows = as_assistant_of::<EarlierRow>(
        concat!(
            readable_cte!(),
            ", answered AS (
               SELECT t.id, t.question, t.answer,
                      t.origin = $7 AND t.agreed_at = $8 AND NOT EXISTS (
                        SELECT 1 FROM ai_sources s
                         WHERE s.workspace_id = $1 AND s.turn_id = t.id AND NOT ",
            is_there!("s.page_id"),
            ") AS may_go
                 FROM ai_turns t
                WHERE t.workspace_id = $1 AND t.conversation_id = $5 AND t.id < $6
                  AND t.standing = 'kept' AND t.state IN ('done', 'stopped', 'cut_off')
                  AND t.answer <> ''
                ORDER BY t.id DESC LIMIT $9
             )
             SELECT CASE WHEN may_go THEN question END AS question,
                    CASE WHEN may_go THEN answer END AS answer
               FROM answered ORDER BY id"
        ),
        workspace,
        person,
    )
    .bind(turn.conversation.0)
    .bind(turn.id.0)
    .bind(turn.used.origin.as_str())
    .bind(OffsetDateTime::from(turn.agreed_at))
    .bind(MOST_EARLIER);
    Ok(rows.fetch_all(tx.conn()).await?)
}

/// Those of the pages of this turn that are not there for the assistant now.
async fn gone(tx: &mut WorkspaceTx, turn: &RunningTurn) -> Result<Vec<PageId>, DbError> {
    if turn.given().is_empty() {
        return Ok(Vec::new());
    }
    let (workspace, person) = (turn.scope.workspace_id(), turn.scope.user_id());
    let given: Vec<Uuid> = turn.given().iter().map(|page| page.0).collect();
    let rows = as_assistant_of::<(Uuid,)>(
        concat!(
            readable_cte!(),
            "SELECT given.id FROM unnest($5::uuid[]) AS given(id) WHERE NOT ",
            is_there!("given.id"),
        ),
        workspace,
        person,
    )
    .bind(given);
    let gone = rows.fetch_all(tx.conn()).await?;
    Ok(gone.into_iter().map(|(page,)| PageId(page)).collect())
}

impl Db {
    /// Asks whether `turn` may call the provider once more, with about `about_to_send` tokens, and what may go
    /// in that call. Ask before every call, and send only what this one says: see the module.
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
        about_to_send: u32,
    ) -> Result<GoOn, DbError> {
        retry(|| self.go_on_with_ai_turn_once(turn, about_to_send)).await
    }

    async fn go_on_with_ai_turn_once(
        &self,
        turn: &RunningTurn,
        about_to_send: u32,
    ) -> Result<GoOn, DbError> {
        let mut tx = match self.write_in(&turn.scope).await {
            Err(DbError::Refused(Refusal::SIGN_IN_FIRST)) => {
                return Ok(failed(AiTurnFailure::SignedOut));
            }
            // Whoever has left has no conversation any more either: the turn went with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(GoOn::NotThere),
            tx => tx?,
        };
        let (workspace, person) = (turn.scope.workspace_id(), turn.scope.user_id());
        if !is_running(tx.conn(), turn).await? {
            return Ok(GoOn::NotThere);
        }
        let (used, at) = match assistant_for(tx.conn(), workspace, person).await? {
            AssistantFor::Off | AssistantFor::NotForGuests => {
                return Ok(failed(AiTurnFailure::SwitchedOff));
            }
            AssistantFor::NotAgreed { .. } => return Ok(failed(AiTurnFailure::NotAgreed)),
            AssistantFor::Agreed { used, at } => (used, at),
        };
        // It began for one address, one model and one agreement. Another one of any is another turn.
        if used != turn.used {
            return Ok(failed(AiTurnFailure::SwitchedOff));
        }
        if at != turn.agreed_at {
            return Ok(failed(AiTurnFailure::NotAgreed));
        }
        let connection = used.choice.connection_id;
        let day = match room(tx.conn(), workspace, person, connection).await? {
            None => return Ok(failed(AiTurnFailure::SwitchedOff)),
            Some(Room::UsedUp { resets_at }) => {
                return Ok(GoOn::End(TurnEnd::OverLimit { resets_at }));
            }
            Some(Room::Left { day }) => day,
        };
        let rows = earlier(&mut tx, turn).await?;
        let left_out = rows.iter().filter(|row| row.question.is_none()).count();
        let earlier = rows.into_iter().filter_map(|row| {
            let (question, answer) = (row.question?, row.answer?);
            Some(decode(question).map(|question| Earlier {
                question,
                answer: AnswerText::cut(answer),
            }))
        });
        let earlier = earlier.collect::<Result<_, _>>()?;
        let gone = gone(&mut tx, turn).await?;
        let by = (workspace, person);
        let reserved = reserve(tx.conn(), by, connection, day, about_to_send).await?;
        tx.commit().await?;
        Ok(GoOn::Send(MaySend {
            earlier,
            left_out: u32::try_from(left_out).unwrap_or(u32::MAX),
            gone,
            reserved,
        }))
    }
}
