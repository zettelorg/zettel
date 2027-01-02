//! One search, from the request to the answer.
//!
//! Before that, [`own::wait`](super::own::wait) waits for what this person has just changed.
//!
//! 1. What this person can read, and what they opened and marked, is read from the database.
//! 2. The index says what fits, and the database which of that they may see (`look.rs`).
//!    Beside that, pages that say the same in other words are looked for (`similar.rs`).
//! 3. What is shown is read once more for this person, in one statement: whoever has lost a page by now does not
//!    get it. Then the texts are cut (`hits.rs`).
//!
//! Nothing here gives up after a time, but for what is similar. How long a search takes depends a little on pages that its reader cannot
//! see, so that would tell something about them. A search ends early when nobody waits for it any more, and when
//! the index has counted too much work on pages that this person can read.
//!
//! The one thing with a limit in time is the wait before it, for pages of their own. Whoever writes the index does one
//! thing after the other, and a little at the same time for all workspaces. So somebody whose own page is not there in
//! time learns that the server has much to do, as from anything that is slow. They do not learn whose work that is, nor
//! in which workspace, nor that it is about pages at all: the index may be made anew, or the disk may be slow.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use zettel_api::{
    ApiErrorCode, IndexState, MeaningState, PageId, QueryRead, SearchCount, SearchCursor,
    SearchPlace, SearchRequest, SearchResponse,
};
use zettel_db::search::{FoundPage, Searcher};
use zettel_db::{DbError, Scope};
use zettel_find::{Favourite, Visits};
use zettel_index::{Asker, Broken, Cause, Comments, Index, OwnPage, People, ReadableLists};

use super::desk::{Desk, Open};
use super::hits::{self, Page};
use super::look::{Look, Results, Stop, days_since, look};
use super::own::OwnChanges;
use super::similar::{self, InView, Meant};
use super::spaces;
use super::wanted::{Called, Wanted};
use crate::app_error::AppError;
use crate::{AppState, Lane};

/// How often to begin again with another index, or because all that was found is gone.
const TRIES: usize = 3;
/// How long somebody waits in the line. Longer than any request may take, so it is not this that ends one.
const PATIENCE: Duration = Duration::from_secs(60);
/// A search that takes longer than this is written down.
const SLOW: Duration = Duration::from_millis(250);

/// Why a try has come to nothing, if it can be tried again.
enum Again {
    /// The index is damaged, and another one is being made.
    Index(Broken),
    /// Somebody took away all that would have been shown, and there is more.
    NothingLeft,
}

pub(super) async fn search(
    state: &AppState,
    scope: &Scope,
    request: SearchRequest,
    own: OwnChanges,
) -> Result<SearchResponse, AppError> {
    let db = state.db();
    let (tags, people) = tokio::try_join!(
        db.tags_called(scope, &request.tags),
        db.people_called(scope, &request.created_by)
    )?;
    let called = Called { tags, people };
    let wanted = Wanted::read(request, called, OffsetDateTime::now_utc())?;
    let wanted = Arc::new(wanted);
    let mut meant = similar::read(state, (scope.user_id(), scope.workspace_id()), &wanted).await;
    let line = &state.search().shared.line;
    let _turn = line.turn(scope.user_id(), PATIENCE).await?;
    let pages = pages(state, scope, (&wanted, &mut meant), own);
    let (answer, spaces) = tokio::try_join!(pages, spaces::named(state, scope, &wanted))?;
    Ok(SearchResponse { spaces, ..answer })
}

/// The pages, and all that is said about them.
async fn pages(
    state: &AppState,
    scope: &Scope,
    (wanted, meant): (&Arc<Wanted>, &mut Meant),
    own: OwnChanges,
) -> Result<SearchResponse, AppError> {
    let mut broken = None;
    for _ in 0..TRIES {
        match once(state, scope, (wanted, meant), own).await? {
            Ok(answer) => return Ok(answer),
            Err(Again::Index(cause)) => broken = Some(cause),
            Err(Again::NothingLeft) => {}
        }
    }
    match broken {
        Some(cause) => Err(AppError::SearchUnavailable(cause.into())),
        // Whoever goes on finds whatever is left.
        None => Ok(SearchResponse {
            spaces: Vec::new(),
            items: Vec::new(),
            read_as: Vec::new(),
            query: QueryRead::default(),
            complete: SearchCount::All { pages: 0 },
            index: own.on(IndexState::Ready),
            similar: Vec::new(),
            meaning: MeaningState::NotAsked,
            next: None,
        }),
    }
}

async fn once(
    state: &AppState,
    scope: &Scope,
    (wanted, meant): (&Arc<Wanted>, &mut Meant),
    own: OwnChanges,
) -> Result<Result<SearchResponse, Again>, AppError> {
    let began = Instant::now();
    let db = state.db();
    // Before the index is taken: see `Desk::open`.
    let (searcher, below) = tokio::try_join!(db.searcher(scope), async {
        match wanted.filters.below.as_slice() {
            [] => Ok(Vec::new()),
            roots => db.pages_below(scope, roots).await,
        }
    })?;
    let search = state.search();
    let (desk, open) = search.open(scope.workspace_id(), &searcher.lists).await?;
    let Open {
        index,
        moved,
        standing,
    } = open;
    let lists = searcher.lists.iter().count();
    let index_state = match standing.is_behind_for(&searcher.lists) {
        true => IndexState::Building,
        false => IndexState::Ready,
    };
    let asked = Look {
        wanted: Arc::clone(wanted),
        lists: ReadableLists::new(searcher.lists.iter(), comments_for(scope)),
        moved,
        people: People::new(
            searcher
                .people
                .iter()
                .map(|(user, name)| (*user, name.as_str())),
        ),
        filters: wanted.for_index(below),
        asker: asker(scope, &searcher, wanted.now),
    };
    let looked_in = Arc::clone(&index);
    let in_view = InView::of(&index, &asked);
    let nearby = similar::nearby(state, scope.workspace_id(), meant.query(), in_view);
    let results = search.shared.cpu.converse(
        Lane::Search,
        move |database| look(&looked_in, &asked, database),
        |pages| {
            let (db, wanted) = (db.clone(), Arc::clone(wanted));
            async move {
                let confirmed = db.confirm(scope, &wanted.filters, &pages).await;
                confirmed.map_err(AppError::from)
            }
        },
    );
    let (results, nearby) = meant.left.beside(results, nearby).await;
    let mut nearby = nearby.unwrap_or_else(|| MeaningState::Busy.into());
    let results: Result<Results, Stop> = results?;
    let results = match results {
        Ok(results) => results,
        Err(Stop::Index(broken)) => return failed(broken, &desk, &index),
        Err(Stop::InVain) => return Err(gone()),
    };
    if wanted.is_a_scrap() && !results.query.not_found.is_empty() {
        nearby.is_nothing_said();
    }
    let took = began.elapsed();
    if took > SLOW {
        // Without the text: what somebody looks for is nobody's business.
        let words = wanted.text.split_whitespace().count();
        let (files, effort) = (results.files, results.effort);
        tracing::info!(?took, lists, files, words, effort, "a slow search");
    }
    let sure = results.sure.clone();
    let similar = similar::show(state, scope, wanted, (&nearby, &sure));
    let (answer, similar) = meant
        .left
        .beside(show(state, scope, wanted, results), similar)
        .await;
    let (similar, meaning) = match similar.flatten() {
        Some(similar) => (similar, nearby.state),
        None => (Vec::new(), MeaningState::Busy),
    };
    let Some(shown) = answer? else {
        return Ok(Err(Again::NothingLeft));
    };
    Ok(Ok(SearchResponse {
        spaces: Vec::new(),
        items: shown.items,
        read_as: shown.read_as,
        query: shown.query,
        complete: shown.complete,
        index: own.on(index_state),
        similar,
        meaning,
        next: shown.next,
    }))
}

/// What people say about a page is nothing that somebody hears of who is not told of people: see `Scope::names_people`.
fn comments_for(scope: &Scope) -> Comments {
    if scope.names_people() {
        Comments::Told
    } else {
        Comments::Withheld
    }
}

fn asker(scope: &Scope, searcher: &Searcher, now: OffsetDateTime) -> Asker {
    let own = searcher.own.iter().map(|own| {
        let visits = own
            .visits
            .map(|(score, at)| Visits::new(f64::from(score), days_since(at, now)));
        let favourite = if own.is_favorite {
            Favourite::Yes
        } else {
            Favourite::No
        };
        (own.page, OwnPage { visits, favourite })
    });
    Asker {
        user: scope.user_id(),
        now: now.into(),
        own: own.collect(),
    }
}

fn failed(
    broken: Broken,
    desk: &Desk,
    index: &Arc<Index>,
) -> Result<Result<SearchResponse, Again>, AppError> {
    match broken {
        Broken::TooMuch => Err(AppError::refused(
            ApiErrorCode::SearchTooBroad,
            "this search matches too much to look through: add a word or a filter",
        )),
        // It may be this search and not the index, and would then be the same in every other one.
        Broken::Damaged(Cause::Panic(_)) => {
            desk.is_doubted(index);
            Err(AppError::SearchUnavailable(broken.into()))
        }
        Broken::Damaged(_) => {
            desk.is_damaged(index);
            Ok(Err(Again::Index(broken)))
        }
        // It is about to be exchanged.
        Broken::Elsewhere => Ok(Err(Again::Index(broken))),
        // No open files, or no memory: nothing is wrong with the index.
        Broken::Unavailable(_) | Broken::NotWritten(_) => {
            Err(AppError::SearchUnavailable(broken.into()))
        }
    }
}

/// Nobody gets this.
fn gone() -> AppError {
    AppError::SearchUnavailable(anyhow::anyhow!("nobody waits for this search any more"))
}

/// What is shown of the results.
struct Shown {
    items: Vec<zettel_api::SearchHit>,
    read_as: Vec<zettel_api::ReadAs>,
    query: QueryRead,
    complete: SearchCount,
    next: Option<SearchCursor>,
}

impl Shown {
    fn nothing() -> Self {
        Self {
            items: Vec::new(),
            read_as: Vec::new(),
            query: QueryRead::default(),
            complete: SearchCount::All { pages: 0 },
            next: None,
        }
    }
}

/// What people say about those of the pages that were found by a comment.
pub(super) async fn said_about(
    state: &AppState,
    scope: &Scope,
    pages: &[PageId],
) -> Result<HashMap<PageId, Vec<String>>, DbError> {
    let mut said: HashMap<PageId, Vec<String>> = HashMap::new();
    if !pages.is_empty() {
        for (page, words) in state.db().said_about(scope, pages).await? {
            said.entry(page).or_default().push(words);
        }
    }
    Ok(said)
}

/// Reads what is shown of the results, and cuts it. `None` if there were results and all are gone.
async fn show(
    state: &AppState,
    scope: &Scope,
    wanted: &Arc<Wanted>,
    results: Results,
) -> Result<Option<Shown>, AppError> {
    let Results {
        rows,
        has_more,
        query,
        complete,
        ..
    } = results;
    if rows.is_empty() {
        return Ok(Some(Shown {
            query,
            complete,
            ..Shown::nothing()
        }));
    }
    let db = state.db();
    let ids: Vec<_> = rows.iter().map(|row| row.page).collect();
    let commented = rows.iter().filter(|row| row.detail.elsewhere.in_comment);
    let commented: Vec<_> = commented.map(|row| row.page).collect();
    let (found, mut said) = tokio::try_join!(
        db.found_pages(scope, &ids),
        said_about(state, scope, &commented)
    )?;
    let mut found: HashMap<_, FoundPage> = found.into_iter().map(|it| (it.node.id, it)).collect();
    let pages = rows.into_iter().filter_map(|row| {
        let found = found.remove(&row.page)?;
        let said = said.remove(&row.page).unwrap_or_default();
        Some(Page { row, found, said })
    });
    let mut pages: Vec<Page> = pages.collect();
    // Made of a page that is sent, and so of one that its reader knows.
    let Some(last) = pages.last() else {
        return Ok((!has_more).then(Shown::nothing));
    };
    let next = SearchPlace {
        as_of: wanted.now.unix_timestamp(),
        rank: last.row.rank,
        page_id: last.row.page,
    };
    let next = has_more.then(|| SearchCursor::from(next));
    let wanted = Arc::clone(wanted);
    let cpu = &state.search().shared.cpu;
    let mut cut = cpu
        .run(Lane::Search, move || {
            let cut = pages.iter().map(Page::cut).collect::<Vec<_>>();
            (pages, cut)
        })
        .await?;
    hits::look_further(state, scope, &mut cut).await?;
    let (cut_pages, cuts) = cut;
    pages = cut_pages;
    let read_as = hits::read_as(&pages, &wanted.text);
    let hits = hits::without_repetition(pages.into_iter().zip(cuts).collect());
    let hits = hits
        .into_iter()
        .map(|(page, cut)| page.into_hit(cut, &wanted.text));
    Ok(Some(Shown {
        items: hits.collect(),
        read_as,
        query,
        complete,
        next,
    }))
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
