//! A question to the assistant and its answer, as they are stored and read.

use std::collections::BTreeMap;
use std::fmt;

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AiConversationId, AiConversationTurns, AiModelName, AiQuestion, AiTurnFailure, AiTurnId,
    AiTurnStanding, AiTurnState, PageId, PartOf, SearchText, Timestamp, WIRE_LIMITS, WorkspaceId,
    kept_of_answer,
};

use crate::DbError;
use crate::codec::decode;
use crate::tree::part;

/// What one page that a turn names weighs in a part of a conversation, in characters: the most that its title,
/// its id and its icon take on the way to a screen.
const PAGE_WEIGHT: i64 = 700;

/// What a model wrote, as far as it came, and as it can be stored and shown. `Debug` does not show it: an
/// answer says what is on pages.
///
/// Only [`AnswerText::of`] makes one from what a provider sent, and what is read from the database was one. So
/// nothing that ends a turn meets a character that the database does not take.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct AnswerText(String);

impl AnswerText {
    /// The most characters that are stored. `ai_turns_answer_check` says the same.
    pub const MAX_CHARS: usize = WIRE_LIMITS.assistant_answer_chars;

    /// What an answer keeps of what a model `wrote` ([`kept_of_answer`]), and its beginning if that is longer
    /// than what is stored.
    ///
    /// A character that it does not keep is left out, and the answer is not refused for it: it shows
    /// nothing, and whoever can make a model write one, by a page that it reads, could otherwise end every
    /// question about that page.
    #[must_use]
    pub fn of(wrote: &str) -> Self {
        let kept = kept_of_answer(wrote);
        Self(kept.chars().take(Self::MAX_CHARS).collect())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AnswerText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AnswerText(..)")
    }
}

/// Something that the model looked up. `Debug` says only what kind it is: the words of a search come from what
/// somebody asked.
#[derive(Clone, PartialEq, Eq)]
pub enum Lookup {
    Search { words: SearchText },
    Page { page: PageId },
    Spaces,
    Tags,
    Recent,
}

impl Lookup {
    /// Every word that [`Lookup::kind`] gives.
    pub const KINDS: [&'static str; 5] = ["search", "page", "spaces", "tags", "recent"];

    /// The word for it in `ai_lookups.kind`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Search { .. } => "search",
            Self::Page { .. } => "page",
            Self::Spaces => "spaces",
            Self::Tags => "tags",
            Self::Recent => "recent",
        }
    }

    fn read(kind: &str, words: Option<String>, page: Option<Uuid>) -> Option<Self> {
        Some(match kind {
            "search" => Self::Search {
                words: SearchText::try_from(words?).ok()?,
            },
            "page" => Self::Page {
                page: PageId(page?),
            },
            "spaces" => Self::Spaces,
            "tags" => Self::Tags,
            "recent" => Self::Recent,
            _ => return None,
        })
    }

    pub(super) fn words(&self) -> Option<&str> {
        match self {
            Self::Search { words } => Some(words.as_str()),
            Self::Page { .. } | Self::Spaces | Self::Tags | Self::Recent => None,
        }
    }

    pub(super) fn page(&self) -> Option<Uuid> {
        match self {
            Self::Page { page } => Some(page.0),
            Self::Search { .. } | Self::Spaces | Self::Tags | Self::Recent => None,
        }
    }
}

impl fmt::Debug for Lookup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind())
    }
}

/// A question and its answer as they are stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTurn {
    pub id: AiTurnId,
    pub question: AiQuestion,
    pub answer: AnswerText,
    pub state: AiTurnState,
    pub standing: AiTurnStanding,
    /// The pages that it rests on, by their numbers in the conversation.
    pub sources: Vec<(u32, PageId)>,
    /// Those of them of which the model was given nothing in this turn: an earlier answer rests on them, and
    /// went to the model with the question.
    pub from_before: Vec<PageId>,
    pub looked_up: Vec<Lookup>,
    pub model: AiModelName,
    pub started_at: Timestamp,
}

impl StoredTurn {
    /// Every page that it names.
    pub(super) fn pages(&self) -> impl Iterator<Item = PageId> {
        let read = self.looked_up.iter().filter_map(Lookup::page);
        let rests_on = self.sources.iter().map(|(_, page)| page.0);
        rests_on.chain(read).map(PageId)
    }
}

#[derive(sqlx::FromRow)]
struct TurnRow {
    id: Uuid,
    question: String,
    answer: String,
    state: String,
    failure: Option<String>,
    resets_at: Option<OffsetDateTime>,
    standing: String,
    model: String,
    started_at: OffsetDateTime,
    /// How many turns were looked at for the part that this row is in.
    there: i64,
}

impl TryFrom<TurnRow> for StoredTurn {
    type Error = DbError;

    fn try_from(row: TurnRow) -> Result<Self, DbError> {
        let why: Option<AiTurnFailure> = row.failure.as_deref().map(decode).transpose()?;
        let state = AiTurnState::read(&row.state, why, row.resets_at.map(Into::into));
        Ok(Self {
            id: AiTurnId(row.id),
            question: decode(row.question)?,
            answer: AnswerText(row.answer),
            state: state.ok_or_else(|| unknown("state of a turn"))?,
            standing: decode(row.standing.as_str())?,
            sources: Vec::new(),
            from_before: Vec::new(),
            looked_up: Vec::new(),
            model: decode(row.model)?,
            started_at: row.started_at.into(),
        })
    }
}

fn unknown(what: &'static str) -> DbError {
    DbError::Internal(anyhow::anyhow!("a stored value is no {what}"))
}

/// A part of the turns of a conversation, the newest first, and where it goes on: up to as many as are wanted, and
/// only as many as weigh no more than a part may together (`WIRE_LIMITS.assistant_part_chars`). The last one
/// is always there, whatever it weighs.
pub(super) async fn turns_of(
    pool: &sqlx::PgPool,
    workspace: WorkspaceId,
    conversation: AiConversationId,
    wanted: PartOf<AiConversationTurns>,
) -> Result<(Vec<StoredTurn>, Option<AiTurnId>), DbError> {
    // The weights are added up from the newest on, and no answer that is not sent is read.
    let rows: Vec<TurnRow> = sqlx::query_as(
        "WITH last AS (
           SELECT t.id, char_length(t.answer) + $6 * (
                    (SELECT count(*) FROM ai_sources s
                      WHERE s.workspace_id = t.workspace_id AND s.turn_id = t.id)
                  + (SELECT count(*) FROM ai_lookups l
                      WHERE l.workspace_id = t.workspace_id AND l.turn_id = t.id)) AS weight
             FROM ai_turns t
            WHERE t.workspace_id = $1 AND t.conversation_id = $2 AND t.id < $3
            ORDER BY t.id DESC LIMIT $4
         ), weighed AS (
           SELECT id, sum(weight) OVER newest_first AS so_far, row_number() OVER newest_first AS place,
                  count(*) OVER () AS there
             FROM last WINDOW newest_first AS (ORDER BY id DESC)
         )
         SELECT t.id, t.question, t.answer, t.state, t.failure, t.resets_at, t.standing, t.model,
                t.started_at, w.there
           FROM weighed w JOIN ai_turns t ON t.workspace_id = $1 AND t.id = w.id
          WHERE w.place = 1 OR (w.place < $4 AND w.so_far <= $5)
          ORDER BY t.id DESC",
    )
    .bind(workspace.0)
    .bind(conversation.0)
    .bind(part::before(wanted.after.map(|turn| turn.0)))
    .bind(part::limit(wanted.limit))
    .bind(i64::try_from(WIRE_LIMITS.assistant_part_chars).unwrap_or(i64::MAX))
    .bind(PAGE_WEIGHT)
    .fetch_all(pool)
    .await?;
    // One more was looked at than a part has, so more than are sent means that there are older ones.
    let there = rows.first().map_or(0, |row| row.there);
    let has_older = i64::try_from(rows.len()).is_ok_and(|sent| sent < there);
    let turns = rows.into_iter().map(StoredTurn::try_from);
    let mut turns: Vec<StoredTurn> = turns.collect::<Result<_, _>>()?;
    let next = turns.last().filter(|_| has_older).map(|turn| turn.id);
    add_named(pool, workspace, &mut turns).await?;
    Ok((turns, next))
}

/// One question of a conversation. `None` if it has none of that id.
pub(super) async fn turn_of(
    pool: &sqlx::PgPool,
    workspace: WorkspaceId,
    conversation: AiConversationId,
    turn: AiTurnId,
) -> Result<Option<StoredTurn>, DbError> {
    let row: Option<TurnRow> = sqlx::query_as(
        "SELECT id, question, answer, state, failure, resets_at, standing, model, started_at, 1::bigint AS there
           FROM ai_turns WHERE workspace_id = $1 AND conversation_id = $2 AND id = $3",
    )
    .bind(workspace.0)
    .bind(conversation.0)
    .bind(turn.0)
    .fetch_optional(pool)
    .await?;
    let mut turns: Vec<StoredTurn> = row
        .map(StoredTurn::try_from)
        .into_iter()
        .collect::<Result<_, _>>()?;
    add_named(pool, workspace, &mut turns).await?;
    Ok(turns.pop())
}

/// Adds to each turn what it rests on and what was looked up in it.
async fn add_named(
    pool: &sqlx::PgPool,
    workspace: WorkspaceId,
    turns: &mut [StoredTurn],
) -> Result<(), DbError> {
    let ids: Vec<Uuid> = turns.iter().map(|turn| turn.id.0).collect();
    let sources = sqlx::query_as(
        "SELECT turn_id, page_id, number, from_before FROM ai_sources
          WHERE workspace_id = $1 AND turn_id = ANY($2) ORDER BY number",
    );
    let sources = sources.bind(workspace.0).bind(&ids).fetch_all(pool);
    let looked_up = sqlx::query_as(
        "SELECT turn_id, kind, words, page_id FROM ai_lookups
          WHERE workspace_id = $1 AND turn_id = ANY($2) ORDER BY step",
    );
    let looked_up = looked_up.bind(workspace.0).bind(&ids).fetch_all(pool);
    let (sources, looked_up): (Vec<SourceRow>, Vec<LookupRow>) =
        tokio::try_join!(sources, looked_up)?;
    let mut by_id: BTreeMap<Uuid, &mut StoredTurn> =
        turns.iter_mut().map(|turn| (turn.id.0, turn)).collect();
    for (turn, page, number, is_from_before) in sources {
        if let Some(turn) = by_id.get_mut(&turn) {
            turn.sources.push((decode(number)?, PageId(page)));
            if is_from_before {
                turn.from_before.push(PageId(page));
            }
        }
    }
    for (turn, kind, words, page) in looked_up {
        let lookup = Lookup::read(&kind, words, page).ok_or_else(|| unknown("lookup"))?;
        if let Some(turn) = by_id.get_mut(&turn) {
            turn.looked_up.push(lookup);
        }
    }
    Ok(())
}

/// A row of `ai_sources`: the turn, the page that it rests on, the number of that page in the conversation,
/// and whether the turn has it from an earlier answer.
pub(super) type SourceRow = (Uuid, Uuid, i32, bool);

type LookupRow = (Uuid, String, Option<String>, Option<Uuid>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_of_a_lookup_is_read_as_the_lookup_that_gives_it() {
        for kind in Lookup::KINDS {
            let read = Lookup::read(kind, Some("soup".to_owned()), Some(Uuid::nil()));
            assert_eq!(read.map(|it| it.kind()), Some(kind));
        }
        assert_eq!(Lookup::read("letters", None, None), None);
    }
}
