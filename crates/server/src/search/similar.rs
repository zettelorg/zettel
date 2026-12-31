//! Pages that say the same in other words, beside what is found by words.
//!
//! The two never touch: `items` is what it would be without this, page for page, and whatever goes wrong here only means that
//! nothing is similar. While the words are looked for, a model reads the question, and then the numbers of the pages that
//! this person can open are compared with it (`ReadableView::nearest`).
//!
//! Only the model has a limit in time. It reads the question before any page is looked at, so whether it was quick enough says
//! nothing about pages. How long the rest takes depends on pages that this person can read, and on no others.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::timeout;
use zettel_api::{MeaningState, PageId, SearchHit, SearchResponse, WorkspaceId};
use zettel_db::Scope;
use zettel_db::search::FoundPage;
use zettel_index::{
    Coverage, Filters, Index, Kept, Near, NearPiece, Nearest, Nearness, Passages, People,
    ReadableLists,
};
use zettel_meaning::{OfComments, OfText, QueryVector};

use super::look::{Look, Stop};
use super::passage::{Similar, hit};
use super::wanted::Wanted;
use crate::app_error::AppError;
use crate::cpu::{Asking, InVain};
use crate::meaning::{Meaning, NotUnderstood};
use crate::{AppState, Lane};

/// How long the model may take for a question. It waits for one piece of a page at most, and for questions of others.
const PATIENCE: Duration = Duration::from_millis(500);
/// The least cosine of a page that says something similar. It was chosen by a hundred questions about made-up pages, and
/// belongs to the model.
const LEAST: f32 = 0.43;
/// How many pages are taken to choose from. Some have all of the words, and are left out here.
const NEAREST: usize = 50;

/// What was found near, before anybody has asked the database about it.
#[derive(Debug)]
pub(super) struct Nearby {
    pages: Vec<Near>,
    pub(super) state: MeaningState,
}

impl From<MeaningState> for Nearby {
    fn from(state: MeaningState) -> Self {
        Self {
            pages: Vec::new(),
            state,
        }
    }
}

/// What this person can see, as [`Look`] has it.
pub(super) struct InView {
    index: Arc<Index>,
    lists: ReadableLists,
    moved: HashSet<PageId>,
    people: People,
    filters: Filters,
}

impl InView {
    pub(super) fn of(index: &Arc<Index>, look: &Look) -> Self {
        Self {
            index: Arc::clone(index),
            lists: look.lists.clone(),
            moved: look.moved.clone(),
            people: look.people.clone(),
            filters: look.filters.clone(),
        }
    }
}

/// The pages that are near to what somebody looks for. It never fails: then nothing is.
pub(super) async fn nearby(
    state: &AppState,
    workspace: WorkspaceId,
    wanted: &Wanted,
    view: InView,
) -> Nearby {
    let Some(meaning) = state.meaning().filter(|meaning| !meaning.is_off()) else {
        return MeaningState::Off.into();
    };
    if !wanted.asks_for_meaning() {
        return MeaningState::NotAsked.into();
    }
    let query = match timeout(PATIENCE, meaning.query(wanted.text.clone())).await {
        Ok(Ok(query)) => query,
        Err(_elapsed) => return MeaningState::Busy.into(),
        Ok(Err(NotUnderstood::NotReady)) => return MeaningState::Building.into(),
        Ok(Err(error)) => {
            tracing::warn!(?error, "nobody knows what a search means");
            return MeaningState::Busy.into();
        }
    };
    let nearest = compare(state, meaning, workspace, (query, view)).await;
    let Nearest {
        pages,
        coverage,
        unread,
    } = match nearest {
        Ok(Ok(nearest)) => nearest,
        // The search by words has the same trouble with the index, and says so.
        Ok(Err(_stop)) => return MeaningState::Busy.into(),
        Err(error) => {
            tracing::warn!(?error, "a search by meaning has failed");
            return MeaningState::Busy.into();
        }
    };
    let state = match coverage {
        Coverage::InPart => MeaningState::InPart,
        Coverage::Whole if unread > 0 => MeaningState::Building,
        Coverage::Whole => MeaningState::Ready,
    };
    Nearby { pages, state }
}

async fn compare(
    state: &AppState,
    meaning: &Meaning,
    workspace: WorkspaceId,
    (query, view): (QueryVector, InView),
) -> Result<Result<Nearest, Stop>, AppError> {
    let wanted = Nearness {
        least: LEAST,
        pages: NEAREST,
        passages: meaning.most_passages(),
    };
    let cpu = &state.search().shared.cpu;
    cpu.converse(
        Lane::Search,
        move |asking: &mut Asking<Question, Answer>| {
            let InView {
                index,
                lists,
                moved,
                people,
                filters,
            } = view;
            let view = index.view_without(&lists, &moved, people)?;
            view.nearest(&query, &mut Numbers(asking), &filters, wanted)
        },
        |question| async move {
            let answer = match question {
                Question::Texts(pages) => Answer::Texts(meaning.texts(workspace, &pages).await?),
                Question::Comments(pages) => {
                    Answer::Comments(meaning.comments(workspace, &pages).await?)
                }
            };
            Ok(answer)
        },
    )
    .await
}

impl From<NotUnderstood> for AppError {
    fn from(error: NotUnderstood) -> Self {
        Self::Internal(error.into())
    }
}

enum Question {
    Texts(Vec<PageId>),
    Comments(Vec<PageId>),
}

enum Answer {
    Texts(Vec<Kept<OfText>>),
    Comments(Vec<Kept<OfComments>>),
}

/// The numbers of pages, for work on the processor.
struct Numbers<'a>(&'a mut Asking<Question, Answer>);

impl Passages for Numbers<'_> {
    type Stop = Stop;

    fn of_texts(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfText>>, Stop> {
        match self.0.ask(Question::Texts(pages.to_vec()))? {
            Answer::Texts(texts) => Ok(texts),
            Answer::Comments(_) => Err(InVain.into()),
        }
    }

    fn of_comments(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfComments>>, Stop> {
        match self.0.ask(Question::Comments(pages.to_vec()))? {
            Answer::Comments(comments) => Ok(comments),
            Answer::Texts(_) => Err(InVain.into()),
        }
    }
}

/// What the answer has of these pages: of those that this person may see now, and of none in `sure`, which have all of the
/// words.
pub(super) async fn show(
    state: &AppState,
    scope: &Scope,
    wanted: &Wanted,
    (nearby, sure): (&Nearby, &HashSet<PageId>),
) -> Result<Vec<SearchHit>, AppError> {
    let others = nearby
        .pages
        .iter()
        .filter(|near| !sure.contains(&near.page));
    let others: Vec<&Near> = others.collect();
    if others.is_empty() {
        return Ok(Vec::new());
    }
    let db = state.db();
    let ids: Vec<PageId> = others.iter().map(|near| near.page).collect();
    let confirmed = db.confirm(scope, &wanted.filters, &ids).await?;
    let confirmed: HashSet<PageId> = confirmed.iter().map(|page| page.id()).collect();
    let shown = others.into_iter().filter(|it| confirmed.contains(&it.page));
    let shown: Vec<Near> = shown.take(SearchResponse::MAX_SIMILAR).copied().collect();
    let ids: Vec<PageId> = shown.iter().map(|near| near.page).collect();
    let by_comment = shown.iter().filter(|near| match near.piece {
        NearPiece::Comment(_) => true,
        NearPiece::Text(_) => false,
    });
    let by_comment: Vec<PageId> = by_comment.map(|near| near.page).collect();
    let (found, mut said) = tokio::try_join!(
        async { Ok::<_, AppError>(db.found_pages(scope, &ids).await?) },
        async { Ok(super::flow::said_about(state, scope, &by_comment).await?) },
    )?;
    let mut found: HashMap<_, FoundPage> = found.into_iter().map(|it| (it.node.id, it)).collect();
    let pages = shown.into_iter().filter_map(|near| {
        Some(Similar {
            found: found.remove(&near.page)?,
            said: said.remove(&near.page).unwrap_or_default(),
            piece: near.piece,
        })
    });
    let pages: Vec<Similar> = pages.collect();
    let cpu = &state.search().shared.cpu;
    let hits = cpu.run(Lane::Search, move || pages.into_iter().map(hit).collect());
    Ok(hits.await?)
}
