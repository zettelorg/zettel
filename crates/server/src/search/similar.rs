//! Pages that say the same in other words, beside what is found by words.
//!
//! The two never touch: `items` is what it would be without this, page for page, and whatever goes wrong here only means that
//! nothing is similar.
//!
//! 1. A model reads the question, before the search has its place in the line: so nobody else waits for a model that is slow.
//! 2. While the words are looked for, the numbers of the pages that this person can open are compared with it
//!    (`ReadableView::nearest`).
//! 3. While the pages with the words are read once more, so are those that are shown here.
//!
//! **Nobody waits for all of that longer than [`PATIENCE`]**: whatever the search waits for this alone is counted, over all
//! three. If that is used up, the state is `busy`, and what was read of the database until then stays in memory for the next
//! search. How long it takes depends on pages that this person can read, and on how much the server has to do.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::{Instant, timeout};
use zettel_api::{MeaningState, PageId, SearchHit, SearchResponse, UserId, WorkspaceId};
use zettel_db::Scope;
use zettel_db::meaning::ReadSpaces;
use zettel_db::search::FoundPage;
use zettel_index::{
    Coverage, Filters, Index, Kept, Near, NearPiece, Nearest, Nearness, Passages, People,
    ReadableLists,
};
use zettel_meaning::{OfComments, OfText};

use super::look::{Look, Stop};
use super::passage::{Similar, hit};
use super::wanted::Wanted;
use crate::app_error::AppError;
use crate::cpu::{Asking, InVain};
use crate::meaning::{Asked, Meaning, NotUnderstood};
use crate::{AppState, Lane};

/// How long a search waits for this in all, when it has nothing else to wait for.
const PATIENCE: Duration = Duration::from_millis(500);
/// How many pages are taken to choose from. Some have all of the words, and are left out here.
const NEAREST: usize = 50;

/// What the question means.
pub(super) struct Meant {
    query: Result<Arc<Asked>, MeaningState>,
    /// One for the whole search, however often it begins again.
    pub(super) left: Patience,
}

/// How much longer a search waits for what is similar.
#[derive(Debug)]
pub(super) struct Patience(Duration);

impl Patience {
    async fn wait<T>(&mut self, second: impl Future<Output = T>) -> Option<T> {
        let began = Instant::now();
        let done = timeout(self.0, second).await.ok();
        self.0 = self.0.saturating_sub(began.elapsed());
        done
    }

    /// Both beside each other. The second is given up, `None`, if it takes too long after the first.
    pub(super) async fn beside<A, B>(
        &mut self,
        first: impl Future<Output = A>,
        second: impl Future<Output = B>,
    ) -> (A, Option<B>) {
        let (mut first, mut second) = (std::pin::pin!(first), std::pin::pin!(second));
        tokio::select! {
            biased;
            first = &mut first => (first, self.wait(second).await),
            second = &mut second => (first.await, Some(second)),
        }
    }
}

impl Meant {
    /// The question as numbers, or why there are none.
    pub(super) fn query(&self) -> Result<Arc<Asked>, MeaningState> {
        self.query.clone()
    }
}

/// Has a model read what somebody looks for.
pub(super) async fn read(
    state: &AppState,
    (asker, workspace): (UserId, WorkspaceId),
    wanted: &Wanted,
) -> Meant {
    let mut left = Patience(PATIENCE);
    let query = understand(state, (asker, workspace, wanted), &mut left).await;
    let query = query.map(Arc::new);
    Meant { query, left }
}

async fn understand(
    state: &AppState,
    (asker, workspace, wanted): (UserId, WorkspaceId, &Wanted),
    left: &mut Patience,
) -> Result<Asked, MeaningState> {
    let meaning = state.meaning().filter(|meaning| !meaning.is_off());
    let meaning = meaning.ok_or(MeaningState::Off)?;
    if let Some(state) = wanted.not_by_meaning() {
        return Err(state);
    }
    let query = meaning.query(asker, workspace, wanted.text.clone());
    match left.wait(query).await {
        Some(Ok(query)) => Ok(query),
        None => Err(MeaningState::Busy),
        Some(Err(NotUnderstood::TooMany)) => Err(MeaningState::Busy),
        Some(Err(NotUnderstood::NotReady | NotUnderstood::NotWanted)) => {
            Err(MeaningState::Building)
        }
        Some(Err(NotUnderstood::Away)) => Err(MeaningState::Busy),
        // What a provider says can have the question in it.
        Some(Err(NotUnderstood::Stuck(stuck))) => {
            tracing::warn!(error = %stuck, "the model of somebody else does not read a question");
            Err(MeaningState::Busy)
        }
        Some(Err(error)) => {
            tracing::warn!(?error, "nobody knows what a search means");
            Err(MeaningState::Busy)
        }
    }
}

/// What was found near, before anybody has asked the database about it.
#[derive(Debug)]
pub(super) struct Nearby {
    pages: Vec<Near>,
    pub(super) state: MeaningState,
}

impl Nearby {
    /// What was asked is no word. A model gives numbers for that as well, and some page is near to any numbers.
    pub(super) fn is_nothing_said(&mut self) {
        self.pages.clear();
        self.state = match self.state {
            MeaningState::Off => MeaningState::Off,
            MeaningState::NotAsked
            | MeaningState::Never
            | MeaningState::Ready
            | MeaningState::Building
            | MeaningState::InPart
            | MeaningState::Busy => MeaningState::Never,
        };
    }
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
    query: Result<Arc<Asked>, MeaningState>,
    view: InView,
) -> Nearby {
    let query = match query {
        Ok(query) => query,
        Err(state) => return state.into(),
    };
    let Some(meaning) = state.meaning() else {
        return MeaningState::Off.into();
    };
    let is_of_before = query.is_of_before;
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
        Coverage::Whole if unread > 0 || is_of_before => MeaningState::Building,
        Coverage::Whole => MeaningState::Ready,
    };
    Nearby { pages, state }
}

async fn compare(
    state: &AppState,
    meaning: &Meaning,
    workspace: WorkspaceId,
    (query, view): (Arc<Asked>, InView),
) -> Result<Result<Nearest, Stop>, AppError> {
    let (texts, comments) = meaning.compares();
    let wanted = Nearness {
        least: query.least,
        pages: NEAREST,
        texts,
        comments,
    };
    // They are left out here, and not among what is read: whoever asks is told that everything was read that can be.
    let left_out = match query.spaces {
        ReadSpaces::All => Vec::new(),
        ReadSpaces::OpenToAi => state.db().spaces_closed_to_ai(workspace).await?,
    };
    let scan = &meaning.scan(workspace, query.made_by);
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
            let pages = (&filters, left_out.as_slice());
            view.nearest(&query.vector, &mut Numbers(asking), pages, wanted)
        },
        |question| async move {
            let answer = match question {
                Question::Texts(pages) => Answer::Texts(scan.texts(&pages).await?),
                Question::Comments(pages) => Answer::Comments(scan.comments(&pages).await?),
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
/// words. Of several that show the same there is the nearest one: copies with a title of their own.
async fn hits_of(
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
    let shown: Vec<Near> = shown.copied().collect();
    let mut said = HashSet::new();
    let mut hits = Vec::new();
    // Twice as many as are shown, and the next ones only if most of these say the same.
    for some in shown.chunks(SearchResponse::MAX_SIMILAR * 2) {
        let is_new = |hit: &SearchHit| match &hit.snippet {
            Some(snippet) => {
                let parts = snippet.parts.iter().map(|part| part.text.as_str());
                said.insert((snippet.heading.clone(), parts.collect::<String>()))
            }
            None => true,
        };
        hits.extend(
            read_hits(state, scope, some)
                .await?
                .into_iter()
                .filter(is_new),
        );
        if hits.len() >= SearchResponse::MAX_SIMILAR {
            break;
        }
    }
    hits.truncate(SearchResponse::MAX_SIMILAR);
    Ok(hits)
}

/// What is said of these pages, for whoever may see them.
async fn read_hits(
    state: &AppState,
    scope: &Scope,
    shown: &[Near],
) -> Result<Vec<SearchHit>, AppError> {
    let db = state.db();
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
    let pages = shown.iter().filter_map(|near| {
        Some(Similar {
            found: found.remove(&near.page)?,
            said: said.remove(&near.page).unwrap_or_default(),
            piece: near.piece,
            words: near.words,
        })
    });
    let pages: Vec<Similar> = pages.collect();
    let cpu = &state.search().shared.cpu;
    let hits = cpu.run(Lane::Search, move || pages.into_iter().map(hit).collect());
    Ok(hits.await?)
}

/// What is shown, or nothing: a search that has found words is an answer, whatever happens here.
pub(super) async fn show(
    state: &AppState,
    scope: &Scope,
    wanted: &Wanted,
    found: (&Nearby, &HashSet<PageId>),
) -> Option<Vec<SearchHit>> {
    match hits_of(state, scope, wanted, found).await {
        Ok(hits) => Some(hits),
        Err(error) => {
            tracing::warn!(?error, "similar pages cannot be shown");
            None
        }
    }
}

#[cfg(test)]
#[path = "similar_tests.rs"]
mod tests;
