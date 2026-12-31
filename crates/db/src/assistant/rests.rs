//! What a turn rests on, and what of a conversation goes to a provider again for it.
//!
//! An answer says what was on the pages that the model read for it. And the model wrote it with the earlier
//! answers before it, which say what was on theirs: "say that again as a list" rests on no page of its own, and
//! says all that the answer before it said. So **a turn rests on its own pages and on those of every earlier
//! answer that went to the model with it**, and `ai_sources` has a row for each. [`hand_out`] is the one place
//! that decides which earlier answers go along, and it makes their pages the turn's in the same transaction.
//!
//! An answer goes to a provider again only if
//!
//! - it went to the same address before, and under the agreement that still stands: one that was taken back
//!   and given again is another one, and
//! - every page that it rests on is there for the assistant of this person right now: readable for them, in a
//!   space that is open to it, and not in the trash.
//!
//! That is one statement ([`answered`]), and it holds through any number of answers that repeat one another,
//! because each of them rests on all that the ones before it rested on.
//!
//! The pages of a turn are written down here, before the call that can carry something of them for the first
//! time: whatever tells the model of a page says so to its turn first (`RunningTurn::give`), and asks here
//! before it calls the provider. So there is no answer about a page that `ai_sources` does not know.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AiQuestion, PageId, UserId, WorkspaceId};

use super::stored::{AnswerText, SourceRow};
use super::turns::RunningTurn;
use crate::access::{as_assistant_of, list_of, readable_cte};
use crate::codec::decode;
use crate::write::WorkspaceTx;
use crate::{Db, DbError};

/// How many earlier questions of a conversation are looked at. Older ones are not sent again.
const MOST_EARLIER: i64 = 50;

/// How many pages a turn may rest on through the earlier answers that go along with it. Answers that would
/// take it over that are left out, the oldest first. It bounds what one question to the database reads: the
/// last [`MOST_EARLIER`] turns have this many pages each at most, beside those that the model was given in them.
const MOST_FROM_BEFORE: usize = 300;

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

/// What of a conversation goes along with the next call for a turn. Nothing does without a conversation.
#[derive(Debug, Default)]
pub(super) struct HandedOut {
    /// The oldest first.
    pub(super) earlier: Vec<Earlier>,
    pub(super) left_out: u32,
    /// The pages that the turn rests on through earlier answers and that are there for the assistant, with
    /// their numbers in the conversation.
    pub(super) from_before: Vec<(u32, PageId)>,
    /// The pages that the turn rests on and that are not there for the assistant any more.
    pub(super) gone: Vec<PageId>,
}

/// An earlier answer: with its text if it may go again, without if not.
#[derive(sqlx::FromRow)]
struct AnsweredRow {
    id: Uuid,
    question: Option<String>,
    answer: Option<String>,
}

/// The last answers of the conversation before `turn`, the newest first, each with its text if it may go
/// again. This is the rule about sending again, and the only place that has it.
async fn answered(tx: &mut WorkspaceTx, turn: &RunningTurn) -> Result<Vec<AnsweredRow>, DbError> {
    let (workspace, person) = (turn.scope.workspace_id(), turn.scope.user_id());
    let rows = as_assistant_of::<AnsweredRow>(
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
             SELECT id, CASE WHEN may_go THEN question END AS question,
                    CASE WHEN may_go THEN answer END AS answer
               FROM answered ORDER BY id DESC"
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

/// The rows of `ai_sources` of these turns.
async fn sources_of(
    tx: &mut WorkspaceTx,
    turn: &RunningTurn,
    of: &[Uuid],
) -> Result<Vec<SourceRow>, DbError> {
    let rows = sqlx::query_as(
        "SELECT turn_id, page_id, number, from_before FROM ai_sources
          WHERE workspace_id = $1 AND turn_id = ANY($2)",
    )
    .bind(turn.scope.workspace_id().0)
    .bind(of);
    Ok(rows.fetch_all(tx.conn()).await?)
}

/// Stores which pages the model was given something of in the turn so far. The call that follows is the first
/// that can carry something of them to the provider.
async fn record(tx: &mut WorkspaceTx, turn: &RunningTurn) -> Result<(), DbError> {
    let (pages, numbers, numbered) = turn.sources();
    if pages.is_empty() {
        return Ok(());
    }
    // A page that the turn had from an earlier answer is one that the model was given now.
    sqlx::query(
        "INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number, numbered)
         SELECT $1, $2, $3, given.page_id, given.number, given.numbered
           FROM unnest($4::uuid[], $5::int[], $6::bool[]) AS given(page_id, number, numbered)
         ON CONFLICT (workspace_id, turn_id, page_id) DO UPDATE SET from_before = FALSE",
    )
    .bind(turn.scope.workspace_id().0)
    .bind(turn.conversation.0)
    .bind(turn.id.0)
    .bind(pages)
    .bind(numbers)
    .bind(numbered)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Makes these pages what the turn rests on through earlier answers. One that it rests on already stays as
/// it is.
async fn rest_on(
    tx: &mut WorkspaceTx,
    turn: &RunningTurn,
    pages: &BTreeMap<Uuid, i32>,
) -> Result<(), DbError> {
    if pages.is_empty() {
        return Ok(());
    }
    let (ids, numbers): (Vec<Uuid>, Vec<i32>) =
        pages.iter().map(|(page, number)| (*page, *number)).unzip();
    sqlx::query(
        "INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number, from_before)
         SELECT $1, $2, $3, before.page_id, before.number, TRUE
           FROM unnest($4::uuid[], $5::int[]) AS before(page_id, number)
         ON CONFLICT (workspace_id, turn_id, page_id) DO NOTHING",
    )
    .bind(turn.scope.workspace_id().0)
    .bind(turn.conversation.0)
    .bind(turn.id.0)
    .bind(ids)
    .bind(numbers)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Those of the pages that the turn rests on which are not there for the assistant now.
async fn gone(tx: &mut WorkspaceTx, turn: &RunningTurn) -> Result<Vec<PageId>, DbError> {
    let (workspace, person) = (turn.scope.workspace_id(), turn.scope.user_id());
    let rows = as_assistant_of::<(Uuid,)>(
        concat!(
            readable_cte!(),
            "SELECT s.page_id FROM ai_sources s
              WHERE s.workspace_id = $1 AND s.turn_id = $5 AND NOT ",
            is_there!("s.page_id"),
        ),
        workspace,
        person,
    )
    .bind(turn.id.0);
    let gone = rows.fetch_all(tx.conn()).await?;
    Ok(gone.into_iter().map(|(page,)| PageId(page)).collect())
}

/// Whether this page is there for the assistant of `person` now, by the same rule.
pub(super) async fn is_there_now(
    conn: &mut PgConnection,
    (workspace, person): (WorkspaceId, UserId),
    page: PageId,
) -> Result<bool, DbError> {
    let row = as_assistant_of::<(bool,)>(
        concat!(
            readable_cte!(among list_of!("$5")),
            "SELECT ",
            is_there!("$5")
        ),
        workspace,
        person,
    )
    .bind(page.0);
    Ok(row.fetch_one(conn).await?.0)
}

impl Db {
    /// Those of `pages` that are there for the assistant of whoever asked, by the rule that decides later whether the
    /// answer may go on resting on them. Only of these the model may be told by a page that names them: a turn that
    /// rested on another one would be told at once that it is gone.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_for_ai_turn(
        &self,
        turn: &RunningTurn,
        pages: &BTreeSet<PageId>,
    ) -> Result<BTreeSet<PageId>, DbError> {
        if pages.is_empty() {
            return Ok(BTreeSet::new());
        }
        let (workspace, person) = (turn.scope.workspace_id(), turn.scope.user_id());
        let ids: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
        let rows = as_assistant_of::<(Uuid,)>(
            concat!(
                readable_cte!(),
                "SELECT named.id FROM unnest($5::uuid[]) AS named(id) WHERE ",
                is_there!("named.id"),
            ),
            workspace,
            person,
        )
        .bind(ids);
        let rows = rows.fetch_all(&self.pool).await?.into_iter();
        Ok(rows.map(|(page,)| PageId(page)).collect())
    }
}

/// Which of the answers that may go again fit, the newest first: an answer goes along while the pages that
/// the turn rests on through it and the newer ones are no more than [`MOST_FROM_BEFORE`].
struct Fitting {
    /// The pages of the turn itself, which take no room: the model was given them, or they are from before
    /// already.
    own: BTreeSet<Uuid>,
    /// The pages that the turn rests on through earlier answers after this, with their numbers.
    from_before: BTreeMap<Uuid, i32>,
    /// Those of them that it did not rest on yet.
    new: BTreeMap<Uuid, i32>,
    /// By turn, the pages that it rests on.
    pages: BTreeMap<Uuid, Vec<(Uuid, i32)>>,
}

impl Fitting {
    /// From the rows of `turn` and of the answers that may go again.
    fn new(turn: Uuid, sources: Vec<SourceRow>) -> Self {
        let mut fitting = Self {
            own: BTreeSet::new(),
            from_before: BTreeMap::new(),
            new: BTreeMap::new(),
            pages: BTreeMap::new(),
        };
        for (of, page, number, is_from_before) in sources {
            if of != turn {
                fitting.pages.entry(of).or_default().push((page, number));
            } else if is_from_before {
                fitting.from_before.insert(page, number);
            } else {
                fitting.own.insert(page);
            }
        }
        fitting
    }

    /// Takes the answer of `turn` along, if the pages that it rests on fit.
    fn takes(&mut self, turn: Uuid) -> bool {
        let pages = self.pages.remove(&turn).unwrap_or_default();
        let is_known = |page: &Uuid| self.own.contains(page) || self.from_before.contains_key(page);
        let more: Vec<(Uuid, i32)> = pages
            .into_iter()
            .filter(|(page, _)| !is_known(page))
            .collect();
        if self.from_before.len() + more.len() > MOST_FROM_BEFORE {
            return false;
        }
        self.new.extend(more.iter().copied());
        self.from_before.extend(more);
        true
    }

    /// Which of the last answers go along, as question and answer, the newest first, and how many do not:
    /// those that may not go again, and all from the first one on that does not fit. So what is sent is the
    /// end of the conversation, without a hole that the pages of one answer made.
    fn choose(&mut self, answered: Vec<AnsweredRow>) -> (Vec<(String, String)>, u32) {
        let mut chosen = Vec::new();
        let mut left_out = 0_u32;
        let mut is_full = false;
        for row in answered {
            let (Some(question), Some(answer)) = (row.question, row.answer) else {
                left_out = left_out.saturating_add(1);
                continue;
            };
            is_full = is_full || !self.takes(row.id);
            if is_full {
                left_out = left_out.saturating_add(1);
            } else {
                chosen.push((question, answer));
            }
        }
        (chosen, left_out)
    }
}

/// Decides what of the conversation goes along with the next call for `turn`, and makes the turn rest on it:
/// the pages that the model was given in the turn so far, and those of every earlier answer that is handed out
/// here. Whoever calls the provider sends the earlier answers that this returns, and none that it has from
/// before.
pub(super) async fn hand_out(
    tx: &mut WorkspaceTx,
    turn: &RunningTurn,
) -> Result<HandedOut, DbError> {
    record(tx, turn).await?;
    let answered = answered(tx, turn).await?;
    let may_go = answered.iter().filter(|row| row.answer.is_some());
    let mut of: Vec<Uuid> = may_go.map(|row| row.id).collect();
    of.push(turn.id.0);
    let mut fitting = Fitting::new(turn.id.0, sources_of(tx, turn, &of).await?);
    let (chosen, left_out) = fitting.choose(answered);
    let earlier = chosen.into_iter().rev().map(|(question, answer)| {
        Ok(Earlier {
            question: decode(question)?,
            answer: AnswerText::of(&answer),
        })
    });
    let earlier: Vec<Earlier> = earlier.collect::<Result<_, DbError>>()?;
    rest_on(tx, turn, &fitting.new).await?;
    let gone = gone(tx, turn).await?;
    let from_before = fitting.from_before.into_iter();
    let from_before = from_before.map(|(page, number)| Ok((decode(number)?, PageId(page))));
    let mut from_before: Vec<(u32, PageId)> = from_before.collect::<Result<_, DbError>>()?;
    // Of a page that is gone nothing is said any more, also not that an answer rested on it.
    from_before.retain(|(_, page)| !gone.contains(page));
    from_before.sort_unstable_by_key(|(number, _)| *number);
    Ok(HandedOut {
        earlier,
        left_out,
        from_before,
        gone,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TURN: Uuid = Uuid::from_u128(1);

    /// The rows of an answer that rests on the pages `from..from + pages`.
    fn answer(id: u128, from: u128, pages: u128) -> Vec<SourceRow> {
        let rows =
            (from..from + pages).map(|page| (Uuid::from_u128(id), Uuid::from_u128(page), 1, false));
        rows.collect()
    }

    #[test]
    fn earlier_answers_go_along_while_the_pages_that_they_rest_on_fit() {
        // The model was given one page in the turn, and the turn has another one from before.
        let mut rows = vec![
            (TURN, Uuid::from_u128(1000), 1, false),
            (TURN, Uuid::from_u128(1001), 1, true),
        ];
        // The newest answer rests on both and on 248 more, the one before it on 52 others, the oldest on one.
        rows.extend(answer(4, 1000, 250));
        rows.extend(answer(3, 2000, 52));
        rows.extend(answer(2, 3000, 1));
        let mut fitting = Fitting::new(TURN, rows.clone());
        assert!(fitting.takes(Uuid::from_u128(4)));
        assert_eq!((fitting.from_before.len(), fitting.new.len()), (249, 248));
        // 301 pages from before are one too many, and nothing of that answer is taken.
        assert!(!fitting.takes(Uuid::from_u128(3)));
        assert_eq!((fitting.from_before.len(), fitting.new.len()), (249, 248));

        // With one page less it is exactly as many as a turn may have from before.
        rows.retain(|(_, page, _, _)| *page != Uuid::from_u128(2051));
        let mut fitting = Fitting::new(TURN, rows);
        assert!(fitting.takes(Uuid::from_u128(4)) && fitting.takes(Uuid::from_u128(3)));
        assert_eq!(fitting.from_before.len(), MOST_FROM_BEFORE);
        assert!(!fitting.takes(Uuid::from_u128(2)));
        // An answer that rests on nothing, or on what is there already, always fits.
        assert!(fitting.takes(Uuid::from_u128(9)));
        assert_eq!((fitting.from_before.len(), fitting.new.len()), (300, 299));
    }

    fn row(id: u128, text: Option<&str>) -> AnsweredRow {
        AnsweredRow {
            id: Uuid::from_u128(id),
            question: text.map(|_| "And then?".to_owned()),
            answer: text.map(str::to_owned),
        }
    }

    #[test]
    fn what_goes_along_is_the_end_of_the_conversation_without_a_hole() {
        // The newest answer rests on 250 pages and the one before it on 52 others, which is too many. The two
        // before that rest on one page and on nothing, and would fit.
        let mut rows = answer(5, 1000, 250);
        rows.extend(answer(4, 2000, 52));
        rows.extend(answer(3, 3000, 1));
        let mut fitting = Fitting::new(TURN, rows);
        // One between them may not go again at all.
        let answered = vec![
            row(6, None),
            row(5, Some("The newest")),
            row(4, Some("Too many pages")),
            row(3, Some("One page")),
            row(2, Some("No page")),
        ];
        let (chosen, left_out) = fitting.choose(answered);
        let answers: Vec<_> = chosen.iter().map(|(_, answer)| answer.as_str()).collect();
        assert_eq!((answers, left_out), (vec!["The newest"], 4));
        assert_eq!(fitting.from_before.len(), 250);
    }
}
