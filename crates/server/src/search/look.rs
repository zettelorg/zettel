//! Looking into the index for one person.
//!
//! This follows `zettel_index::Search` step by step. The index says which pages may be results. Then the database
//! says which of them this person can open now, and only those count for anything that is decided here: how many
//! were found, whether another step is needed, whether there is more.
//!
//! It runs on a thread of the processor and blocks while it asks the database, without its place there.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use time::OffsetDateTime;
use zettel_api::{
    InParts, PageId, QueryRead, SearchCertainty, SearchCount, SearchRank, SearchResponse,
};
use zettel_db::search::Confirmed;
use zettel_find::constants::{CANDIDATES, ENOUGH, FULL, ROUNDS};
use zettel_find::{
    Authorship, Certainty, Days, Favourite, Found, FoundBy, Hit, Stage, Standing, Step, TermSet,
    Terms, Whole,
};
use zettel_index::{
    Asker, Broken, Candidate, Coverage, Dated, Elsewhere, Filters, Index, Order, People,
    ReadableLists, ReadableView, Respelling, Search,
};

use super::hits::as_typed;
use super::judge::{as_text, judge, missing, words_of};
use super::marks::Marks;
use super::wanted::{By, Wanted};
use crate::cpu::{Asking, InVain};

/// How many results are looked for at once, and shown unless somebody wants fewer.
pub(super) const SHOWN: usize = SearchResponse::MOST as usize;
const _: () = assert!(SHOWN <= FULL, "a part has room for pages that lack a word");

/// Asks the database which pages may be shown.
pub(super) type Database = Asking<Vec<PageId>, Vec<Confirmed>>;

/// Everything that is known before the index is asked.
#[derive(Debug, Clone)]
pub(super) struct Look {
    pub(super) wanted: Arc<Wanted>,
    pub(super) lists: ReadableLists,
    pub(super) moved: HashSet<PageId>,
    pub(super) people: People,
    pub(super) filters: Filters,
    pub(super) asker: Asker,
}

/// Why there is no answer.
#[derive(Debug)]
pub(super) enum Stop {
    Index(Broken),
    /// Whoever searched is gone.
    InVain,
}

impl From<Broken> for Stop {
    fn from(broken: Broken) -> Self {
        Self::Index(broken)
    }
}

impl From<InVain> for Stop {
    fn from(_: InVain) -> Self {
        Self::InVain
    }
}

/// One part of the results.
#[derive(Debug)]
pub(super) struct Results {
    /// In their order.
    pub(super) rows: Vec<Row>,
    /// Whether others come after these, all of which may be shown.
    pub(super) has_more: bool,
    pub(super) query: QueryRead,
    pub(super) complete: SearchCount,
    /// How much work it was.
    pub(super) effort: u64,
    /// In how many files it was looked. Like the effort for the log and for nobody else.
    pub(super) files: usize,
}

/// A page that is a result.
#[derive(Debug)]
pub(super) struct Row {
    pub(super) page: PageId,
    pub(super) rank: SearchRank,
    /// The other name that it was found by.
    pub(super) name: Option<String>,
    pub(super) detail: Detail,
    pub(super) whole: Whole,
    pub(super) marks: Arc<Marks>,
}

/// What is to be said about a result besides its place.
#[derive(Debug, Default)]
pub(super) struct Detail {
    pub(super) spelled: Vec<Respelling>,
    /// What was asked for and is not there.
    pub(super) missing: Vec<String>,
    pub(super) is_in_text: bool,
    /// The title of a page above has some of it.
    pub(super) is_above: bool,
    pub(super) elsewhere: Elsewhere,
    /// The length of its text.
    pub(super) words: u32,
    pub(super) is_in_part: bool,
}

/// Searches, and asks `database` about every page that is found.
pub(super) fn look(index: &Index, look: &Look, database: &mut Database) -> Result<Results, Stop> {
    let view = index.view_without(&look.lists, &look.moved, look.people.clone())?;
    let mut pages = Pages {
        look,
        database,
        known: HashMap::new(),
    };
    let Rows {
        mut rows,
        mut has_more,
        query,
        complete,
    } = match look.wanted.order {
        By::Rank => by_rank(&view, &mut pages)?,
        By::Date(order) => by_date(&view, order, &mut pages)?,
    };
    // Whoever wants fewer gets the first of the same results: how far it is looked does not depend on it.
    has_more |= rows.len() > look.wanted.limit;
    rows.truncate(look.wanted.limit);
    Ok(Results {
        rows,
        has_more,
        query,
        complete,
        effort: view.effort(),
        files: view.files(),
    })
}

/// What the database has said during this search.
struct Pages<'a> {
    look: &'a Look,
    database: &'a mut Database,
    /// `None` for a page that may not be shown.
    known: HashMap<PageId, Option<Confirmed>>,
}

impl Pages<'_> {
    /// Asks about all of these that it was not asked about before.
    fn confirm(&mut self, pages: impl Iterator<Item = PageId>) -> Result<(), Stop> {
        self.database.go_on()?;
        let new: Vec<PageId> = pages
            .filter(|page| !self.known.contains_key(page))
            .collect();
        if new.is_empty() {
            return Ok(());
        }
        self.known.extend(new.iter().map(|page| (*page, None)));
        for confirmed in self.database.ask(new)? {
            self.known.insert(confirmed.id(), Some(confirmed));
        }
        Ok(())
    }

    fn get(&self, page: PageId) -> Option<&Confirmed> {
        self.known.get(&page)?.as_ref()
    }

    fn standing(&self, page: &Confirmed) -> Standing {
        let asker = &self.look.asker;
        let own = asker.own.get(&page.id());
        Standing {
            age: days_since(page.edited(), self.look.wanted.now),
            visits: own.and_then(|own| own.visits),
            favourite: own.map_or(Favourite::No, |own| own.favourite),
            author: match page.author() {
                Some(author) if author == asker.user => Authorship::Own,
                Some(_) | None => Authorship::Other,
            },
            depth: u8::try_from(page.depth()).unwrap_or(u8::MAX),
        }
    }
}

pub(super) fn days_since(then: OffsetDateTime, now: OffsetDateTime) -> Days {
    Days::new((now - then).as_seconds_f64() / 86_400.0)
}

/// The rows, and what there is to say of all of them.
struct Rows {
    rows: Vec<Row>,
    has_more: bool,
    query: QueryRead,
    complete: SearchCount,
}

// ── The best first ────────────────────────────────────────────────────────────────────────────────

/// The pages that were found so far, those that count and nobody else's.
struct Ranking<'a, 'b> {
    pages: &'a mut Pages<'b>,
    found: Found<PageId>,
    /// Whether every page that a step finds was looked at.
    is_all: bool,
    not_found: Vec<String>,
    details: HashMap<PageId, Detail>,
}

fn by_rank(view: &ReadableView, pages: &mut Pages<'_>) -> Result<Rows, Stop> {
    let look = pages.look;
    let wanted = &look.wanted;
    let mut ranking = Ranking {
        pages,
        found: Found::default(),
        is_all: true,
        not_found: Vec::new(),
        details: HashMap::new(),
    };
    let mut search = view.search(&wanted.text, wanted.typing, &look.filters, &look.asker)?;
    // Whoever goes on may come to those that lack something.
    let most = if wanted.after.is_some() {
        FULL
    } else {
        usize::MAX
    };
    while let Some(step) = search.next(ranking.found.sure().min(most))? {
        ranking.take_step(&search, &step)?;
    }
    let read = search
        .steps()
        .terms()
        .map(|terms| query_read(terms, &wanted.text));
    Ok(ranking.rows(read.unwrap_or_default()))
}

impl Ranking<'_, '_> {
    fn take_step(&mut self, search: &Search<'_>, step: &Step) -> Result<(), Stop> {
        let mut matches = search.find(step)?;
        self.found.begin(step.clone());
        if step.stage == Stage::Typed {
            self.not_found = terms_in(&step.terms, matches.unanswered());
        }
        for round in 1..=ROUNDS {
            let candidates = matches.next_candidates()?;
            let candidates = candidates.into_iter();
            let candidates: Vec<_> = candidates.filter(|it| self.found.wants(it.page)).collect();
            self.pages.confirm(candidates.iter().map(|it| it.page))?;
            for candidate in candidates {
                self.add(step, candidate);
            }
            if (round >= step.stage.least_rounds() && self.has_enough()) || !matches.has_more() {
                break;
            }
        }
        self.is_all &= !matches.has_more();
        Ok(())
    }

    /// Whether the next candidates of a step cannot matter.
    ///
    /// For a later part all candidates are looked at: those that were found so far may all belong before it.
    fn has_enough(&self) -> bool {
        self.pages.look.wanted.after.is_none() && self.found.len() > SHOWN
    }

    /// Adds a page, if the database agrees that it is a result.
    fn add(&mut self, step: &Step, candidate: Candidate) {
        let Candidate {
            page,
            body,
            above,
            coverage,
            respelled,
            elsewhere,
            words,
        } = candidate;
        let Some(confirmed) = self.pages.get(page) else {
            return;
        };
        let standing = self.pages.standing(confirmed);
        let has = (body.as_ref(), above);
        let Some((judged, by)) = judge(step, confirmed, has, standing) else {
            return;
        };
        let detail = self.details.entry(page).or_default();
        if detail.spelled.is_empty() {
            detail.spelled = respelled;
        }
        detail.is_in_part |= coverage == Coverage::InPart;
        detail.is_in_text |= body
            .as_ref()
            .is_some_and(|body| body.per_term.iter().any(Option::is_some));
        detail.elsewhere = elsewhere;
        detail.words = words;
        detail.is_above |= !above.is_empty();
        detail.missing = match judged.whole {
            Whole::WordMissing => missing(step, confirmed, has),
            Whole::Title | Whole::AsTyped | Whole::Respelled | Whole::Scattered => Vec::new(),
        };
        self.found.add(page, judged, by);
    }

    fn rows(mut self, read: QueryRead) -> Rows {
        let after = self.pages.look.wanted.after;
        let typed = &self.pages.look.wanted;
        let is_wanted = |hit: &Hit<PageId>| after.is_none_or(|after| comes_after(hit, after));
        let mut marks: Vec<(Step, Arc<Marks>)> = Vec::new();
        let mut rows = Vec::new();
        for (hit, step) in self.found.best(SHOWN + 1, is_wanted) {
            let known = marks.iter().find(|(known, _)| known == step);
            let marks = match known {
                Some((_, marks)) => Arc::clone(marks),
                None => {
                    let new = Arc::new(Marks::of_step(step, &typed.text, typed.typing));
                    marks.push((step.clone(), Arc::clone(&new)));
                    new
                }
            };
            let confirmed = self.pages.get(hit.key);
            rows.push(Row {
                page: hit.key,
                rank: rank(&hit),
                name: confirmed.and_then(|page| name(page, hit.by)),
                detail: self.details.remove(&hit.key).unwrap_or_default(),
                whole: hit.whole,
                marks,
            });
        }
        let has_more = rows.len() > SHOWN;
        rows.truncate(SHOWN);
        let pages = u32::try_from(self.found.sure()).unwrap_or(u32::MAX);
        Rows {
            rows,
            has_more,
            query: QueryRead {
                not_found: self.not_found,
                ..read
            },
            complete: if self.is_all {
                SearchCount::All { pages }
            } else {
                SearchCount::AtLeast { pages }
            },
        }
    }
}

/// These terms of a query, in words.
fn terms_in(terms: &Terms, which: TermSet) -> Vec<String> {
    let terms = terms.terms.iter().enumerate();
    let terms = terms.filter(|(at, _)| which.has(*at));
    terms.map(|(_, term)| as_text(term)).collect()
}

/// What of a query no page has to have, and what none may have.
fn query_read(terms: &Terms, typed: &str) -> QueryRead {
    let ignored = terms.terms.iter().filter(|term| !term.is_required());
    let excluded = terms.excluded.iter().map(|form| words_of(form).join(" "));
    QueryRead {
        ignored: ignored
            .map(|term| as_typed(typed, &as_text(term)))
            .collect(),
        excluded: excluded.map(|words| as_typed(typed, &words)).collect(),
        not_found: Vec::new(),
    }
}

fn name(page: &Confirmed, by: FoundBy) -> Option<String> {
    match by {
        FoundBy::Title => None,
        FoundBy::Name(at) => page.names().get(at).cloned(),
    }
}

fn rank(hit: &Hit<PageId>) -> SearchRank {
    SearchRank::Best {
        certainty: match hit.certainty {
            Certainty::Complete => SearchCertainty::Complete,
            Certainty::Guessed => SearchCertainty::Guessed,
        },
        score: hit.score.get(),
    }
}

/// Whether a page has its place after another: see `SearchRank`.
fn comes_after(hit: &Hit<PageId>, (rank, page): (SearchRank, PageId)) -> bool {
    let SearchRank::Best { score, .. } = rank else {
        return false;
    };
    hit.score
        .get()
        .total_cmp(&score)
        .then(page.cmp(&hit.key))
        .is_lt()
}

// ── By date ───────────────────────────────────────────────────────────────────────────────────────

/// Pages by date. With a text only those that certainly have all of it: a guess would have no place that says so.
fn by_date(view: &ReadableView, order: Order, pages: &mut Pages<'_>) -> Result<Rows, Stop> {
    let look = pages.look;
    let wanted = &look.wanted;
    let after = wanted.after.and_then(|(rank, page)| match rank {
        SearchRank::Date { at } => Some(Dated {
            page,
            at: from_micros(at).into(),
        }),
        SearchRank::Best { .. } => None,
    });
    if !wanted.has_text() {
        let list = |after| view.by_date(&look.filters, &look.asker, order, after, CANDIDATES);
        let listed = listed(pages, after, list)?;
        return Ok(rows_by_date(pages, order, listed, &Arc::new(Marks::none())));
    }
    let mut found: Vec<PageId> = Vec::new();
    let mut marks = Marks::none();
    let mut search = view.search(&wanted.text, wanted.typing, &look.filters, &look.asker)?;
    // On a later part the steps are those that the first part took: it had more than enough.
    let least = if after.is_some() { ENOUGH } else { 0 };
    while let Some(step) = search.next(found.len().max(least))? {
        if step.certainty() == Certainty::Guessed {
            break;
        }
        let list = |after| search.find_by_date(&step, order, after, CANDIDATES);
        let more = listed(pages, after, list)?.into_iter();
        let more = more.filter(|page| is_in_step(pages, &step, *page));
        let more: Vec<PageId> = more.filter(|page| !found.contains(page)).collect();
        found.extend(more);
        marks = Marks::of_step(&step, &wanted.text, wanted.typing);
    }
    Ok(rows_by_date(pages, order, found, &Arc::new(marks)))
}

/// Whether a page that the index lists for a step is a result. A name is compared as it is now.
fn is_in_step(pages: &Pages<'_>, step: &Step, page: PageId) -> bool {
    match step.stage {
        Stage::Title | Stage::InTitle => pages.get(page).is_some_and(|confirmed| {
            let has = (None, TermSet::NONE);
            judge(step, confirmed, has, pages.standing(confirmed)).is_some()
        }),
        Stage::Typed | Stage::InParts | Stage::Inside | Stage::Respelled | Stage::SomeMissing => {
            true
        }
    }
}

/// One page more than are shown of those that `list` gives and that may be shown, if there are as many.
fn listed(
    pages: &mut Pages<'_>,
    mut after: Option<Dated>,
    list: impl Fn(Option<Dated>) -> Result<Vec<Dated>, Broken>,
) -> Result<Vec<PageId>, Stop> {
    let mut found = Vec::new();
    for _ in 0..ROUNDS {
        let part = list(after)?;
        pages.confirm(part.iter().map(|dated| dated.page))?;
        let shown = part.iter().map(|dated| dated.page);
        found.extend(shown.filter(|page| pages.get(*page).is_some()));
        after = part.last().copied();
        if found.len() > SHOWN || part.len() < CANDIDATES {
            break;
        }
    }
    Ok(found)
}

/// The first of these pages, by the dates that the database has.
fn rows_by_date(pages: &Pages<'_>, order: Order, found: Vec<PageId>, marks: &Arc<Marks>) -> Rows {
    let date = |page: &Confirmed| match order {
        Order::EditedNewest | Order::EditedOldest => page.edited(),
        Order::CreatedNewest | Order::CreatedOldest => page.created(),
    };
    let mut dated: Vec<(OffsetDateTime, PageId)> = found
        .into_iter()
        .filter_map(|page| Some((date(pages.get(page)?), page)))
        .collect();
    dated.sort_unstable_by(|(one, page), (next, other)| {
        let by_date = match order {
            Order::EditedNewest | Order::CreatedNewest => next.cmp(one),
            Order::EditedOldest | Order::CreatedOldest => one.cmp(next),
        };
        by_date.then(page.cmp(other))
    });
    let has_more = dated.len() > SHOWN;
    let row = |(at, page)| Row {
        page,
        rank: SearchRank::Date { at: micros(at) },
        name: None,
        detail: Detail {
            is_in_text: true,
            ..Detail::default()
        },
        whole: Whole::AsTyped,
        marks: Arc::clone(marks),
    };
    let pages = u32::try_from(dated.len()).unwrap_or(u32::MAX);
    Rows {
        rows: dated.into_iter().take(SHOWN).map(row).collect(),
        has_more,
        query: QueryRead::default(),
        complete: if has_more {
            SearchCount::AtLeast { pages }
        } else {
            SearchCount::All { pages }
        },
    }
}

/// As fine as the database has it.
fn micros(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1_000).unwrap_or(i64::MAX)
}

fn from_micros(at: i64) -> OffsetDateTime {
    let at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000);
    // Nobody has made a page before the calendar begins, or after it ends.
    at.unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
