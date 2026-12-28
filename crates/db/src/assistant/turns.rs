//! One question to the assistant, from the moment it is asked until it has its answer.
//!
//! A turn is written twice. [`Db::begin_ai_turn`] stores the question as `running`, and is the change that
//! somebody asked for. [`Db::end_ai_turn`] stores everything else in one statement: the answer as far as it
//! came, why it ended, the pages it rests on and what was looked up. So a turn either has all of that or none
//! of it. A server that stops in between leaves a row that is `running`, and [`Db::interrupt_ai_turns`] says so
//! at the next start.
//!
//! No text of a page is stored here, only which pages the model was given something of. That is what decides
//! later whether the answer may go to a provider again: see `asking.rs`.

use std::collections::BTreeMap;

use sqlx::PgExecutor;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AiConversationId, AiQuestion, AiTurnFailure, AiTurnId, AiTurnState, ApiErrorCode, PageId,
    Timestamp,
};

use super::conversations::{of_caller, own};
use super::stored::{AnswerText, Lookup};
use super::usage::{Room, Tokens, room};
use super::workspace::{AssistantFor, AssistantInUse, assistant_for};
use crate::codec::decode;
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope};

/// How many pages one turn may rest on, and how many things it may look up. Whatever runs a turn stops far below
/// both: this is what a row can have at most.
const MOST_GIVEN: usize = 300;
const MOST_LOOKED_UP: usize = 200;

const ONE_AT_A_TIME: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "the assistant is still answering you here: one question at a time",
);

const NOT_THE_LAST: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "only the last question of a conversation can be asked again",
);

/// What somebody asks.
#[derive(Debug, Clone, Copy)]
pub struct AskedTurn<'a> {
    pub conversation: AiConversationId,
    pub question: &'a AiQuestion,
    /// The last question of the conversation, to ask this in its place.
    pub instead_of: Option<AiTurnId>,
}

/// Why a question was not begun, though whoever asks may ask. Nothing is stored then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotBegun {
    /// The workspace has no assistant now.
    Off,
    /// The person has not agreed that their text goes where it goes now.
    NotAgreed,
    /// They or the workspace have used what they may in a day.
    OverLimit { resets_at: Timestamp },
}

/// A question that this server is answering: what the database knows of it, and what the answer will rest on.
/// Only [`Db::begin_ai_turn`] makes one, and [`Db::end_ai_turn`] takes it.
#[derive(Debug)]
pub struct RunningTurn {
    /// Of whoever asked, without the name of their change: that was the beginning.
    pub(super) scope: Scope,
    pub(super) conversation: AiConversationId,
    pub(super) id: AiTurnId,
    pub(super) used: AssistantInUse,
    pub(super) agreed_at: Timestamp,
    /// The number of each page that the conversation has one for.
    numbers: BTreeMap<PageId, u32>,
    /// The number that the next page gets.
    next_number: u32,
    /// The pages of which the model was given something in this turn, in that order.
    given: Vec<PageId>,
    looked_up: Vec<Lookup>,
}

impl RunningTurn {
    #[must_use]
    pub fn id(&self) -> AiTurnId {
        self.id
    }

    /// The connection and the model that it began with. It ends when the workspace uses another.
    #[must_use]
    pub fn used(&self) -> &AssistantInUse {
        &self.used
    }

    /// Notes that the model is given something of `page` in this turn: its title, a snippet or its text.
    /// Returns the number that the page has in the conversation, which the model names it by. `None` when the
    /// turn rests on as many pages as one may: nothing of this one may be given then.
    pub fn give(&mut self, page: PageId) -> Option<u32> {
        if !self.given.contains(&page) {
            if self.given.len() >= MOST_GIVEN {
                return None;
            }
            self.given.push(page);
        }
        if let Some(number) = self.numbers.get(&page) {
            return Some(*number);
        }
        let number = self.next_number;
        self.next_number = number.saturating_add(1);
        self.numbers.insert(page, number);
        Some(number)
    }

    /// The pages that [`RunningTurn::give`] was told of.
    #[must_use]
    pub fn given(&self) -> &[PageId] {
        &self.given
    }

    /// The page that the conversation calls by `number`, if the model was given something of it in this turn.
    #[must_use]
    pub fn cited(&self, number: u32) -> Option<PageId> {
        let mut given = self.given.iter().copied();
        given.find(|page| self.numbers.get(page) == Some(&number))
    }

    /// Notes what the model looked up. More than a turn may have are left out.
    pub fn look_up(&mut self, lookup: Lookup) {
        if self.looked_up.len() < MOST_LOOKED_UP {
            self.looked_up.push(lookup);
        }
    }
}

/// How a turn ends. A turn that the server stopped in is none of these: see [`Db::interrupt_ai_turns`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Done,
    Stopped,
    CutOff,
    Declined,
    OverLimit { resets_at: Timestamp },
    Failed { why: AiTurnFailure },
}

impl From<TurnEnd> for AiTurnState {
    fn from(end: TurnEnd) -> Self {
        match end {
            TurnEnd::Done => Self::Done,
            TurnEnd::Stopped => Self::Stopped,
            TurnEnd::CutOff => Self::CutOff,
            TurnEnd::Declined => Self::Declined,
            TurnEnd::OverLimit { resets_at } => Self::OverLimit { resets_at },
            TurnEnd::Failed { why } => Self::Failed { why },
        }
    }
}

/// Whether the end of a turn was stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Stored,
    /// The turn was not running any more: its conversation was deleted, or its person has left.
    NotThere,
}

/// Whether a turn is still `running`.
pub(super) async fn is_running(
    conn: impl PgExecutor<'_>,
    turn: &RunningTurn,
) -> Result<bool, DbError> {
    let sql = "SELECT EXISTS (SELECT 1 FROM ai_turns
                               WHERE workspace_id = $1 AND id = $2 AND state = 'running')";
    let running = sqlx::query_scalar(sql)
        .bind(turn.scope.workspace_id().0)
        .bind(turn.id.0);
    Ok(running.fetch_one(conn).await?)
}

impl Db {
    /// Stores a question of the caller as the one that is being answered now.
    ///
    /// It asks first whether the assistant works for them ([`assistant_for`]) and whether they and the workspace
    /// have something left of the day, and refuses with [`NotBegun`] if not. Then nothing is stored.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_CONVERSATION`]; `conflict` while another question of theirs is being answered in this
    /// workspace, or if `instead_of` is not the last one; `forbidden` for a guest and for whoever is not a person
    /// at a browser. Otherwise fails if a query fails.
    pub async fn begin_ai_turn(
        &self,
        scope: &Scope,
        asked: AskedTurn<'_>,
    ) -> Result<Result<RunningTurn, NotBegun>, DbError> {
        retry(|| self.begin_ai_turn_once(scope, asked)).await
    }

    async fn begin_ai_turn_once(
        &self,
        scope: &Scope,
        asked: AskedTurn<'_>,
    ) -> Result<Result<RunningTurn, NotBegun>, DbError> {
        own(scope)?;
        let mut tx = self.write_in(scope).await?;
        own(tx.scope())?;
        let (workspace, person) = (scope.workspace_id(), scope.user_id());
        of_caller(tx.conn(), scope, asked.conversation).await?;
        let is_busy: bool = sqlx::query_scalar(
            "SELECT EXISTS (
               SELECT 1 FROM ai_turns t
                 JOIN ai_conversations c ON c.workspace_id = t.workspace_id AND c.id = t.conversation_id
                WHERE t.workspace_id = $1 AND c.user_id = $2 AND t.state = 'running')",
        )
        .bind(workspace.0)
        .bind(person.0)
        .fetch_one(tx.conn())
        .await?;
        if is_busy {
            return Err(ONE_AT_A_TIME.into());
        }
        let (used, agreed_at) = match assistant_for(tx.conn(), workspace, person).await? {
            AssistantFor::Off | AssistantFor::NotForGuests => return Ok(Err(NotBegun::Off)),
            AssistantFor::NotAgreed { .. } => return Ok(Err(NotBegun::NotAgreed)),
            AssistantFor::Agreed { used, at } => (used, at),
        };
        match room(tx.conn(), workspace, person, used.choice.connection_id).await? {
            None => return Ok(Err(NotBegun::Off)),
            Some(Room::UsedUp { resets_at }) => return Ok(Err(NotBegun::OverLimit { resets_at })),
            Some(Room::Left { .. }) => {}
        }
        if let Some(replaced) = asked.instead_of {
            let done = sqlx::query(
                "UPDATE ai_turns SET standing = 'replaced'
                  WHERE workspace_id = $1 AND conversation_id = $2 AND id = $3 AND id = (
                    SELECT id FROM ai_turns WHERE workspace_id = $1 AND conversation_id = $2
                     ORDER BY id DESC LIMIT 1)",
            )
            .bind(workspace.0)
            .bind(asked.conversation.0)
            .bind(replaced.0)
            .execute(tx.conn())
            .await?;
            if done.rows_affected() == 0 {
                return Err(NOT_THE_LAST.into());
            }
        }
        let id = AiTurnId::generate();
        sqlx::query(
            "WITH used AS (
               UPDATE ai_conversations SET used_at = now() WHERE workspace_id = $1 AND id = $2
             ) INSERT INTO ai_turns (workspace_id, id, conversation_id, question, connection_id, origin,
                                     agreed_at, model)
               VALUES ($1, $3, $2, $4, $5, $6, $7, $8)",
        )
        .bind(workspace.0)
        .bind(asked.conversation.0)
        .bind(id.0)
        .bind(asked.question.as_str())
        .bind(used.choice.connection_id.0)
        .bind(used.origin.as_str())
        .bind(OffsetDateTime::from(agreed_at))
        .bind(used.choice.model.as_str())
        .execute(tx.conn())
        .await?;
        let numbers: Vec<(Uuid, i32)> = sqlx::query_as(
            "SELECT DISTINCT s.page_id, s.number FROM ai_sources s
               JOIN ai_turns t ON t.workspace_id = s.workspace_id AND t.id = s.turn_id
              WHERE s.workspace_id = $1 AND t.conversation_id = $2",
        )
        .bind(workspace.0)
        .bind(asked.conversation.0)
        .fetch_all(tx.conn())
        .await?;
        let numbers = numbers.into_iter();
        let numbers = numbers.map(|(page, number)| Ok((PageId(page), decode(number)?)));
        let numbers: BTreeMap<PageId, u32> = numbers.collect::<Result<_, DbError>>()?;
        let last = numbers.values().copied().max().unwrap_or(0);
        let turn = RunningTurn {
            scope: scope.beforehand(),
            conversation: asked.conversation,
            id,
            used,
            agreed_at,
            numbers,
            next_number: last.saturating_add(1),
            given: Vec::new(),
            looked_up: Vec::new(),
        };
        tx.commit().await?;
        Ok(Ok(turn))
    }

    /// Stores how a turn ended, with all that belongs to it, if it is still running. `used` is what the
    /// provider counted for all of it.
    ///
    /// The server does this for whoever began the turn, also when they are signed out by now. It is one
    /// statement, and the second one for a turn finds it ended.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn end_ai_turn(
        &self,
        turn: RunningTurn,
        end: TurnEnd,
        answer: &AnswerText,
        used: Tokens,
    ) -> Result<Ended, DbError> {
        let state = AiTurnState::from(end);
        let (why, resets_at) = match end {
            TurnEnd::Failed { why } => (Some(why.as_str()), None),
            TurnEnd::OverLimit { resets_at } => (None, Some(OffsetDateTime::from(resets_at))),
            TurnEnd::Done | TurnEnd::Stopped | TurnEnd::CutOff | TurnEnd::Declined => (None, None),
        };
        let numbers = turn.given.iter().filter_map(|page| turn.numbers.get(page));
        let numbers: Vec<i32> = numbers
            .map(|number| i32::try_from(*number).unwrap_or(i32::MAX))
            .collect();
        let pages: Vec<Uuid> = turn.given.iter().map(|page| page.0).collect();
        let kinds: Vec<&str> = turn.looked_up.iter().map(Lookup::kind).collect();
        let words: Vec<Option<&str>> = turn.looked_up.iter().map(Lookup::words).collect();
        let read: Vec<Option<Uuid>> = turn.looked_up.iter().map(Lookup::page).collect();
        let ended: Option<(Uuid,)> = sqlx::query_as(
            "WITH ended AS (
               UPDATE ai_turns
                  SET state = $3, failure = $4, resets_at = $5, answer = $6, input_tokens = $7,
                      cached_tokens = $8, output_tokens = $9, ended_at = now()
                WHERE workspace_id = $1 AND id = $2 AND state = 'running'
               RETURNING id
             ), sources AS (
               INSERT INTO ai_sources (workspace_id, turn_id, page_id, number)
               SELECT $1, ended.id, given.page_id, given.number
                 FROM ended, unnest($10::uuid[], $11::int[]) AS given(page_id, number)
             ), lookups AS (
               INSERT INTO ai_lookups (workspace_id, turn_id, position, kind, words, page_id)
               SELECT $1, ended.id, looked.position, looked.kind, looked.words, looked.page_id
                 FROM ended, unnest($12::text[], $13::text[], $14::uuid[])
                        WITH ORDINALITY AS looked(kind, words, page_id, position)
             ) SELECT id FROM ended",
        )
        .bind(turn.scope.workspace_id().0)
        .bind(turn.id.0)
        .bind(state.word())
        .bind(why)
        .bind(resets_at)
        .bind(answer.as_str())
        .bind(i64::from(used.input))
        .bind(i64::from(used.cached))
        .bind(i64::from(used.output))
        .bind(pages)
        .bind(numbers)
        .bind(kinds)
        .bind(words)
        .bind(read)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match ended {
            Some(_) => Ended::Stored,
            None => Ended::NotThere,
        })
    }

    /// Says of every turn that is `running` that the server stopped in the middle of it. For the start of the
    /// server, which is the only one on its database: no turn runs then. Returns how many there were.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn interrupt_ai_turns(&self) -> Result<u64, DbError> {
        let sql =
            "UPDATE ai_turns SET state = 'interrupted', ended_at = now() WHERE state = 'running'";
        Ok(sqlx::query(sql).execute(&self.pool).await?.rows_affected())
    }
}
