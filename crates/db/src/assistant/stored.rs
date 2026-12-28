//! A question to the assistant and its answer, as they are stored and read.

use std::collections::BTreeMap;
use std::fmt;

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AiConversationId, AiModelName, AiQuestion, AiTurnFailure, AiTurnId, AiTurnStanding,
    AiTurnState, PageId, SearchText, Timestamp, WorkspaceId,
};

use crate::DbError;
use crate::codec::decode;

/// How many questions of a conversation one answer has.
const PART: usize = 20;

/// What a model wrote, as far as it came. `Debug` does not show it: an answer says what is on pages.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct AnswerText(String);

impl AnswerText {
    /// The most characters that are stored. `ai_turns_answer_check` says the same.
    pub const MAX_CHARS: usize = 200_000;

    /// `text`, or its beginning if it is longer than what is stored.
    #[must_use]
    pub fn cut(text: String) -> Self {
        match text.char_indices().nth(Self::MAX_CHARS) {
            Some((end, _)) => Self(text[..end].to_owned()),
            None => Self(text),
        }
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
    /// The word for it in `ai_lookups.kind`.
    pub(super) const fn kind(&self) -> &'static str {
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
            looked_up: Vec::new(),
            model: decode(row.model)?,
            started_at: row.started_at.into(),
        })
    }
}

fn unknown(what: &'static str) -> DbError {
    DbError::Internal(anyhow::anyhow!("a stored value is no {what}"))
}

/// Up to [`PART`] turns of a conversation before `before`, the oldest first, and where to go on.
pub(super) async fn turns_before(
    pool: &sqlx::PgPool,
    workspace: WorkspaceId,
    conversation: AiConversationId,
    before: Option<AiTurnId>,
) -> Result<(Vec<StoredTurn>, Option<AiTurnId>), DbError> {
    let rows: Vec<TurnRow> = sqlx::query_as(
        "SELECT id, question, answer, state, failure, resets_at, standing, model, started_at
           FROM ai_turns
          WHERE workspace_id = $1 AND conversation_id = $2 AND ($3::uuid IS NULL OR id < $3)
          ORDER BY id DESC LIMIT $4",
    )
    .bind(workspace.0)
    .bind(conversation.0)
    .bind(before.map(|turn| turn.0))
    .bind(i64::try_from(PART + 1).unwrap_or(i64::MAX))
    .fetch_all(pool)
    .await?;
    let has_earlier = rows.len() > PART;
    let turns = rows.into_iter().take(PART).map(StoredTurn::try_from);
    let mut turns: Vec<StoredTurn> = turns.collect::<Result<_, _>>()?;
    turns.reverse();
    let earlier = turns.first().filter(|_| has_earlier).map(|turn| turn.id);
    let ids: Vec<Uuid> = turns.iter().map(|turn| turn.id.0).collect();
    let sources = sqlx::query_as(
        "SELECT turn_id, page_id, number FROM ai_sources
          WHERE workspace_id = $1 AND turn_id = ANY($2) ORDER BY number",
    );
    let sources = sources.bind(workspace.0).bind(&ids).fetch_all(pool);
    let looked_up = sqlx::query_as(
        "SELECT turn_id, kind, words, page_id FROM ai_lookups
          WHERE workspace_id = $1 AND turn_id = ANY($2) ORDER BY position",
    );
    let looked_up = looked_up.bind(workspace.0).bind(&ids).fetch_all(pool);
    let (sources, looked_up): (Vec<(Uuid, Uuid, i32)>, Vec<LookupRow>) =
        tokio::try_join!(sources, looked_up)?;
    let mut by_id: BTreeMap<Uuid, &mut StoredTurn> =
        turns.iter_mut().map(|turn| (turn.id.0, turn)).collect();
    for (turn, page, number) in sources {
        if let Some(turn) = by_id.get_mut(&turn) {
            turn.sources.push((decode(number)?, PageId(page)));
        }
    }
    for (turn, kind, words, page) in looked_up {
        let lookup = Lookup::read(&kind, words, page).ok_or_else(|| unknown("lookup"))?;
        if let Some(turn) = by_id.get_mut(&turn) {
            turn.looked_up.push(lookup);
        }
    }
    Ok((turns, earlier))
}

type LookupRow = (Uuid, String, Option<String>, Option<Uuid>);
