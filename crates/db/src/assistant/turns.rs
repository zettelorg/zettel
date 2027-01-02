//! One question to the assistant, from the moment it is asked until it has its answer.
//!
//! A turn is written twice. [`Db::begin_ai_turn`] stores the question as `running`, and is the change that
//! somebody asked for. [`Db::end_ai_turn`] stores everything else in one statement: the answer as far as it
//! came, why it ended and what was looked up. So a turn either has all of that or none of it.
//!
//! # A turn always gets an end
//!
//! While a turn is `running`, its person can ask nothing else in the workspace. So there are three ways to an
//! end, and all of them write what one [`TurnEnd`] says:
//!
//! - [`Db::end_ai_turn`], which leaves the turn with its caller. If it fails, the caller still has the turn
//!   and can say it again, or
//! - [`Db::fail_ai_turn`], which stores nothing that a provider wrote, so that nothing in an answer can keep
//!   it from being stored.
//! - A turn that nobody ends, because its server stopped or lost it, is `interrupted`: all of them when a
//!   server starts ([`Db::interrupt_ai_turns`]), those of one person when that person asks the next question, and one that
//!   its person looks at or stops ([`Db::interrupt_ai_turn`]). There is one server on a database, so a turn that it does not
//!   answer has nobody, such as one whose `COMMIT` was stored and never answered. **Ask the server after the look at the
//!   database, never before**: it knows a turn from before it is stored ([`Begins`]) until after its end is.
//!
//! **It ends once.** Each of these statements is about a turn that is `running`, so of several that come at the
//! same moment one ends it and the others find nothing to do. The trigger `ai_turns_end_once` refuses every other one.
//!
//! No text of a page is stored here, only which pages the model was given something of. That is what decides
//! later whether the answer may go to a provider again, so it is stored before the text of a page goes to the
//! provider at all, and not with the answer: see `rests.rs`.

use std::collections::BTreeMap;
use std::time::Duration;

use sqlx::types::time::OffsetDateTime;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;
use zettel_api::{
    AiConversationId, AiQuestion, AiTurnFailure, AiTurnId, ApiErrorCode, Offered, PageId,
    Timestamp, UserId, WorkspaceId,
};

use super::asking::Under;
use super::conversations::{of_caller, own, write_own};
use super::end::TurnEnd;
use super::stored::{AnswerText, Lookup};
use super::usage::{Limit, NoRoom, Tokens, room};
use super::workspace::{AssistantFor, AssistantInUse, assistant_for};
use crate::codec::decode;
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope};

/// The number of each page of a conversation: `$1` is the workspace and `$2` the conversation. A page gets its
/// number in the turn in which the model is first given something of it, and the turns after it that rest on
/// it say the same number again. A question asks this under the lock of the workspace, so it reads one row
/// for a page, however many turns there were.
macro_rules! numbers {
    () => {
        "SELECT page_id, number FROM ai_sources
          WHERE workspace_id = $1 AND conversation_id = $2 AND numbered"
    };
}

/// How many pages the model may be given something of in one turn, and how many things it may look up. Whatever
/// runs a turn stops far below both: this is what a row can have at most.
const MOST_GIVEN: usize = 300;
/// How many of them only because another page names them. So however many links a page has, there is room for what a
/// search finds.
const MOST_ASIDE: usize = 150;
const MOST_LOOKED_UP: usize = 200;

/// How long a question may be `running`. Whatever answers one ends it well before that, waiting for its turn
/// included. One that is older has nobody who answers it any more.
pub const LONGEST_TURN: Duration = Duration::from_secs(15 * 60);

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

/// What the server that is to answer a question says when it begins.
#[derive(Clone, Copy)]
pub struct Begins<'a> {
    /// The server knows it by this already, so nobody takes the question for one that is not answered.
    pub id: AiTurnId,
    /// Whether the server answers this one, or is about to.
    pub is_answered: &'a (dyn Fn(AiTurnId) -> bool + Sync),
}

impl std::fmt::Debug for Begins<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Begins")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Why a question was not begun, though whoever asks may ask. Nothing is stored then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotBegun {
    /// The workspace has no assistant now, or the server none at all.
    Off,
    /// The person has not agreed that their text goes where it goes now.
    NotAgreed,
    /// They or the workspace have used what they may in a day. `limit` says which of the two it was, for the
    /// log of the server: the person is not told.
    OverLimit { resets_at: Timestamp, limit: Limit },
    /// It needs more than they or the workspace may use in a whole day. For help with a text, which is as long as it is.
    LimitTooSmall,
}

/// A question that this server is answering: what the database knows of it, and what the answer will rest on.
/// Only [`Db::begin_ai_turn`] makes one, and [`Db::end_ai_turn`] stores what it has gathered.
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
    /// The first number that this turn gives. A page with a smaller one had it before.
    first_here: u32,
    /// How much the model reads at once, if that is known.
    context_tokens: Option<u32>,
    /// The pages of which the model was given something in this turn, in that order.
    given: Vec<PageId>,
    /// How many of them were given aside first.
    aside: usize,
    looked_up: Vec<Lookup>,
}

impl RunningTurn {
    #[must_use]
    pub fn workspace_id(&self) -> WorkspaceId {
        self.scope.workspace_id()
    }

    #[must_use]
    pub fn id(&self) -> AiTurnId {
        self.id
    }

    /// Under what it goes to the provider.
    pub(super) fn under(&self) -> Under<'_> {
        Under {
            scope: &self.scope,
            used: &self.used,
            agreed_at: self.agreed_at,
        }
    }

    /// The connection and the model that it began with. It ends when the workspace uses another.
    #[must_use]
    pub fn used(&self) -> &AssistantInUse {
        &self.used
    }

    /// How much the model reads at once, in tokens. `None` if nobody knows.
    #[must_use]
    pub fn context_tokens(&self) -> Option<u32> {
        self.context_tokens
    }

    /// The pages of [`RunningTurn::given`] with their numbers.
    #[must_use]
    pub fn numbered(&self) -> Vec<(u32, PageId)> {
        let given = self.given.iter();
        let numbered = given.filter_map(|page| Some((*self.numbers.get(page)?, *page)));
        numbered.collect()
    }

    /// What was noted with [`RunningTurn::look_up`], in its order.
    #[must_use]
    pub fn looked_up(&self) -> &[Lookup] {
        &self.looked_up
    }

    /// Notes that the model is given something of `page` in this turn: its title, a snippet or its text.
    /// Returns the number that the page has in the conversation, which the model names it by. `None` when the
    /// turn rests on as many pages as one may: nothing of this one may be given then.
    #[must_use = "`None` says that nothing of the page may be given to the model"]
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

    /// The same for a page that another one names: the model is given its title and nothing else. There is less room for
    /// these.
    #[must_use = "`None` says that nothing of the page may be given to the model"]
    pub fn give_aside(&mut self, page: PageId) -> Option<u32> {
        let is_new = !self.given.contains(&page);
        if is_new && self.aside >= MOST_ASIDE {
            return None;
        }
        let number = self.give(page)?;
        self.aside += usize::from(is_new);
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

    /// The pages of [`RunningTurn::given`], their numbers, and whether each got its number in this turn, as
    /// three lists of the same length.
    pub(super) fn sources(&self) -> (Vec<Uuid>, Vec<i32>, Vec<bool>) {
        let sources = self.given.iter().filter_map(|page| {
            let number = *self.numbers.get(page)?;
            let stored = i32::try_from(number).unwrap_or(i32::MAX);
            Some(((page.0, stored), number >= self.first_here))
        });
        let ((pages, numbers), numbered) = sources.unzip();
        (pages, numbers, numbered)
    }

    /// Notes what the model looked up. More than a turn may have are left out.
    pub fn look_up(&mut self, lookup: Lookup) {
        if self.looked_up.len() < MOST_LOOKED_UP {
            self.looked_up.push(lookup);
        }
    }
}

/// Whether the end of a turn was stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Stored,
    /// The turn was not running any more. Its conversation was deleted, its person has left, it was
    /// `interrupted`, or an end was stored before: also by an earlier try whose answer never came.
    NotThere,
}

/// How much the model reads at once, in tokens. `None` if nobody knows.
pub(super) async fn context_of(
    conn: &mut PgConnection,
    used: &AssistantInUse,
) -> Result<Option<u32>, DbError> {
    let known: Option<Option<i64>> = sqlx::query_scalar(
        "SELECT context_tokens FROM ai_models WHERE connection_id = $1 AND model = $2",
    )
    .bind(used.choice.connection_id.0)
    .bind(used.choice.model.as_str())
    .fetch_optional(conn)
    .await?;
    known.flatten().map(decode).transpose()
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
    /// It asks first whether the assistant works for them (`assistant_for`) and whether they and the workspace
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
        begins: Begins<'_>,
    ) -> Result<Result<RunningTurn, NotBegun>, DbError> {
        retry(|| self.begin_ai_turn_once(scope, asked, begins)).await
    }

    async fn begin_ai_turn_once(
        &self,
        scope: &Scope,
        asked: AskedTurn<'_>,
        Begins { id, is_answered }: Begins<'_>,
    ) -> Result<Result<RunningTurn, NotBegun>, DbError> {
        own(scope)?;
        if self.ai == Offered::Off {
            return Ok(Err(NotBegun::Off));
        }
        let mut tx = self.write_in(scope).await?;
        own(tx.scope())?;
        let (workspace, person) = (scope.workspace_id(), scope.user_id());
        of_caller(tx.conn(), scope, asked.conversation).await?;
        // A question that nobody answers any more must not keep its person from asking.
        if is_busy(tx.conn(), (workspace, person), is_answered).await? {
            return Err(ONE_AT_A_TIME.into());
        }
        let (used, agreed_at) = match assistant_for(tx.conn(), workspace, person).await? {
            AssistantFor::Off | AssistantFor::NotForGuests => return Ok(Err(NotBegun::Off)),
            AssistantFor::NotAgreed { .. } => return Ok(Err(NotBegun::NotAgreed)),
            AssistantFor::Agreed { used, at } => (used, at),
        };
        match room(tx.conn(), (workspace, person), used.choice.connection_id).await? {
            Some(Ok(())) => {}
            Some(Err(NoRoom::Today { limit, resets_at })) => {
                return Ok(Err(NotBegun::OverLimit { resets_at, limit }));
            }
            // The connection is gone, or a day of it has room for nothing at all.
            None | Some(Err(NoRoom::Never { .. })) => return Ok(Err(NotBegun::Off)),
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
        let context_tokens = context_of(tx.conn(), &used).await?;
        let numbers: Vec<(Uuid, i32)> = sqlx::query_as(numbers!())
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
            first_here: last.saturating_add(1),
            context_tokens,
            given: Vec::new(),
            aside: 0,
            looked_up: Vec::new(),
        };
        tx.commit().await?;
        Ok(Ok(turn))
    }

    /// Stores how a turn ended, with all that belongs to it, if it is still running. `used` is what the
    /// provider counted for all of it.
    ///
    /// The server does this for whoever began the turn, also when they are signed out by now. It is one
    /// statement, and the second one for a turn finds it ended. The turn stays with its caller: whoever got no
    /// answer from the database says it again, or ends the turn with [`Db::fail_ai_turn`].
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn end_ai_turn(
        &self,
        turn: &RunningTurn,
        end: TurnEnd,
        answer: &AnswerText,
        used: Tokens,
    ) -> Result<Ended, DbError> {
        let (state, why, resets_at) = end.columns();
        let (pages, numbers, numbered) = turn.sources();
        let kinds: Vec<&str> = turn.looked_up.iter().map(Lookup::kind).collect();
        let words: Vec<Option<&str>> = turn.looked_up.iter().map(Lookup::words).collect();
        let read: Vec<Option<Uuid>> = turn.looked_up.iter().map(Lookup::page).collect();
        let ended: Option<(Uuid,)> = sqlx::query_as(
            "WITH ended AS (
               UPDATE ai_turns
                  SET state = $3, failure = $4, resets_at = $5, answer = $6, input_tokens = $7,
                      cached_tokens = $8, output_tokens = $9, ended_at = now()
                WHERE workspace_id = $1 AND id = $2 AND state = 'running'
               RETURNING id, conversation_id
             ), sources AS (
               INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number, numbered)
               SELECT $1, ended.conversation_id, ended.id, given.page_id, given.number, given.numbered
                 FROM ended, unnest($10::uuid[], $11::int[], $15::bool[]) AS given(page_id, number, numbered)
               ON CONFLICT (workspace_id, turn_id, page_id) DO UPDATE SET from_before = FALSE
             ), lookups AS (
               INSERT INTO ai_lookups (workspace_id, turn_id, step, kind, words, page_id)
               SELECT $1, ended.id, looked.step, looked.kind, looked.words, looked.page_id
                 FROM ended, unnest($12::text[], $13::text[], $14::uuid[])
                        WITH ORDINALITY AS looked(kind, words, page_id, step)
             ) SELECT id FROM ended",
        )
        .bind(turn.scope.workspace_id().0)
        .bind(turn.id.0)
        .bind(state)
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
        .bind(numbered)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match ended {
            Some(_) => Ended::Stored,
            None => Ended::NotThere,
        })
    }

    /// Ends a turn as `failed`, if it is still running, with nothing that a provider wrote: no answer and
    /// nothing that was looked up. For a turn whose end [`Db::end_ai_turn`] could not store, whatever the
    /// reason was. The pages that it rests on are stored already: see `rests.rs`.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn fail_ai_turn(&self, turn: &RunningTurn) -> Result<Ended, DbError> {
        let why = AiTurnFailure::Other;
        let (state, why, resets_at) = TurnEnd::Failed { why }.columns();
        let ended = sqlx::query(
            "UPDATE ai_turns SET state = $3, failure = $4, resets_at = $5, ended_at = now()
              WHERE workspace_id = $1 AND id = $2 AND state = 'running'",
        )
        .bind(turn.scope.workspace_id().0)
        .bind(turn.id.0)
        .bind(state)
        .bind(why)
        .bind(resets_at)
        .execute(&self.pool)
        .await?;
        Ok(match ended.rows_affected() {
            0 => Ended::NotThere,
            _ => Ended::Stored,
        })
    }

    /// Says of a question of the caller that nobody answers it any more, if it is still running. Only for one that
    /// this server is not answering: the answer to the request that began it was lost, or whatever ran it is gone.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_CONVERSATION`], and as for [`Db::ai_conversations`].
    pub async fn interrupt_ai_turn(
        &self,
        scope: &Scope,
        conversation: AiConversationId,
        turn: AiTurnId,
    ) -> Result<(), DbError> {
        retry(|| self.interrupt_ai_turn_once(scope, conversation, turn)).await
    }

    async fn interrupt_ai_turn_once(
        &self,
        scope: &Scope,
        conversation: AiConversationId,
        turn: AiTurnId,
    ) -> Result<(), DbError> {
        let mut tx = write_own(self, scope).await?;
        of_caller(tx.conn(), scope, conversation).await?;
        let (state, why, resets_at) = TurnEnd::Interrupted.columns();
        sqlx::query(
            "UPDATE ai_turns SET state = $4, failure = $5, resets_at = $6, ended_at = now()
              WHERE workspace_id = $1 AND conversation_id = $2 AND id = $3 AND state = 'running'",
        )
        .bind(scope.workspace_id().0)
        .bind(conversation.0)
        .bind(turn.0)
        .bind(state)
        .bind(why)
        .bind(resets_at)
        .execute(tx.conn())
        .await?;
        tx.commit().await
    }

    /// Says of every turn that is `running` that the server stopped in the middle of it. For the start of the
    /// server, which is the only one on its database: no turn runs then. Returns how many there were.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn interrupt_ai_turns(&self) -> Result<u64, DbError> {
        let (state, why, resets_at) = TurnEnd::Interrupted.columns();
        let ended = sqlx::query(
            "UPDATE ai_turns SET state = $1, failure = $2, resets_at = $3, ended_at = now()
              WHERE state = 'running'",
        )
        .bind(state)
        .bind(why)
        .bind(resets_at)
        .execute(&self.pool)
        .await?;
        Ok(ended.rows_affected())
    }
}

/// Whether a question of this person is being answered in this workspace. Of each that is `running` and has nobody, or is
/// older than [`LONGEST_TURN`], it says first that it is over. Nothing of their answers is stored: nobody has them.
async fn is_busy(
    conn: &mut PgConnection,
    (workspace, person): (WorkspaceId, UserId),
    is_answered: &(dyn Fn(AiTurnId) -> bool + Sync),
) -> Result<bool, DbError> {
    let running: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT t.id, t.started_at < now() - make_interval(secs => $3) FROM ai_turns t
           JOIN ai_conversations c ON c.workspace_id = t.workspace_id AND c.id = t.conversation_id
          WHERE t.workspace_id = $1 AND c.user_id = $2 AND t.state = 'running'",
    )
    .bind(workspace.0)
    .bind(person.0)
    .bind(LONGEST_TURN.as_secs_f64())
    .fetch_all(&mut *conn)
    .await?;
    let lost = running.iter();
    let lost = lost.filter(|(id, is_old)| *is_old || !is_answered(AiTurnId(*id)));
    let lost: Vec<Uuid> = lost.map(|(id, _)| *id).collect();
    if !lost.is_empty() {
        let (state, why, resets_at) = TurnEnd::Interrupted.columns();
        sqlx::query(
            "UPDATE ai_turns SET state = $3, failure = $4, resets_at = $5, ended_at = now()
              WHERE workspace_id = $1 AND id = ANY($2) AND state = 'running'",
        )
        .bind(workspace.0)
        .bind(&lost)
        .bind(state)
        .bind(why)
        .bind(resets_at)
        .execute(conn)
        .await?;
    }
    Ok(lost.len() < running.len())
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod tests;
