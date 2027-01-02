//! Has the model read that an admin of the server has chosen, and keeps no more in memory than that takes.
//!
//! The model that comes with the server is open only while it reads, or while it still answers for another one. Otherwise its
//! memory is for the open pages, and a part of it for the numbers of more pages ([`MeaningMemory::room`]).

use std::future::pending;
use std::sync::Arc;

use tokio::time::sleep;
use zettel_db::meaning::{Earlier, ModelOfPages, PageReader, PageReaders, Standing};
use zettel_db::{DbError, in_time};
use zettel_embed::Embed;
use zettel_meaning::MadeBy;

use super::opening::{self, ModelSource};
use super::queue::PATIENCE;
use super::reader::{Here, Reader};
use super::readers::State;
use super::remote::Theirs;
use super::room::MeaningMemory;
use super::{Shared, worker};
use crate::assistant::way::WaysForPages;
use crate::collab::Beside;

/// Where models come from, and what there is for them.
#[derive(Debug)]
pub(super) struct Sources {
    pub(super) built_in: ModelSource,
    /// `None` where AI is turned off: then the model that comes with the server reads, whatever was chosen.
    pub(super) ways: Option<WaysForPages>,
    pub(super) memory: MeaningMemory,
    pub(super) beside: Beside,
}

/// Goes on until somebody stops it.
pub(super) async fn follow(shared: &Shared) {
    let mut built_in = None;
    loop {
        let found = loop {
            match set_up(shared, &mut built_in).await {
                Ok(found) => break found,
                Err(error) => {
                    tracing::warn!(
                        ?error,
                        "nobody knows which model reads the pages, and the server asks again"
                    );
                    sleep(PATIENCE.again).await;
                }
            }
        };
        let reads = async {
            match shared.readers.now() {
                Some(reader) => {
                    tokio::join!(worker::work(shared, &reader), keep_tidy(shared, &found));
                }
                None => pending().await,
            }
        };
        tokio::select! {
            // Whatever is being done is given up first: it may be for somebody to whom nothing goes any more.
            biased;
            () = shared.readers.again.notified() => {}
            () = reads => {}
        }
    }
}

/// What the database has said. Where AI is off nobody else's model is asked anything, and what it has made stays for the
/// day when AI is on again.
struct Found {
    now: PageReader,
    earlier: Vec<PageReader>,
    /// What these have made is not for anybody at the moment, and stays all the same.
    at_rest: Vec<MadeBy>,
}

impl Found {
    fn of(PageReaders { now, earlier }: PageReaders, is_ai_on: bool) -> Self {
        if is_ai_on {
            return Self {
                now,
                earlier,
                at_rest: Vec::new(),
            };
        }
        let at_rest = std::iter::once(&now).chain(&earlier);
        let at_rest = at_rest.filter_map(|it| match it {
            PageReader::BuiltIn => None,
            PageReader::Theirs(model) => Some(model.tried.made_by()),
        });
        Self {
            at_rest: at_rest.collect(),
            now: PageReader::BuiltIn,
            earlier: Vec::new(),
        }
    }

    fn needs_built_in(&self) -> bool {
        let mut all = std::iter::once(&self.now).chain(&self.earlier);
        all.any(|it| matches!(it, PageReader::BuiltIn))
    }
}

type BuiltIn = Option<Arc<dyn Embed>>;

async fn set_up(shared: &Shared, built_in: &mut BuiltIn) -> Result<Found, DbError> {
    let sources = &shared.sources;
    let readers = in_time(shared.db.page_readers()).await?;
    let found = Found::of(readers, sources.ways.is_some());
    hold(shared, built_in, found.needs_built_in()).await;
    let Some(now) = reader(shared, built_in.as_ref(), &found.now) else {
        shared.readers.set(State::Off);
        shared.make_room(0);
        sources.beside.take(0);
        return Ok(found);
    };
    let before = found.earlier.iter();
    let before = before.map(|it| reader(shared, built_in.as_ref(), it));
    let before: Vec<Option<Reader>> = before.collect();
    // Only the one that comes with the server can be missing here.
    let marks = before.iter().map(|it| match it {
        Some(reader) => Earlier::Known(reader.made_by()),
        None => Earlier::NotOpened,
    });
    let marks: Vec<Earlier> = marks.collect();
    let earlier: Vec<Reader> = before.into_iter().flatten().collect();
    let all: Vec<MadeBy> = earlier.iter().chain([&now]).map(Reader::made_by).collect();
    let done = in_time(shared.db.workspaces_done(&all)).await?;
    let standing = Standing::new(now.made_by(), marks, done);
    // What was compared with another model until now is of no use.
    shared.forget_all();
    let readers = std::iter::once(now).chain(earlier).collect();
    shared.readers.set(State::Reads { standing, readers });
    Ok(found)
}

/// Opens the model that comes with the server or lets go of it, and has the memory for what there is then.
async fn hold(shared: &Shared, built_in: &mut BuiltIn, is_needed: bool) {
    let Sources {
        built_in: source,
        memory,
        beside,
        ..
    } = &shared.sources;
    let is_possible = !matches!(source, ModelSource::Nowhere);
    let room = memory.room(is_needed && is_possible);
    let is_to_open = is_needed && is_possible && built_in.is_none();
    if is_to_open {
        // Nobody asks the one from before any more while this one is opened.
        shared.readers.set(State::Beginning);
        beside.take(room.bytes());
        *built_in = opening::open(&shared.cpu, source.clone()).await;
    }
    if !is_needed && built_in.is_some() {
        *built_in = None;
        shared.readers.set(State::Beginning);
    }
    shared.make_room(room.cache());
    beside.take(room.bytes());
}

fn reader(shared: &Shared, built_in: Option<&Arc<dyn Embed>>, of: &PageReader) -> Option<Reader> {
    match of {
        PageReader::BuiltIn => built_in.map(|model| {
            Reader::Here(Here {
                model: Arc::clone(model),
                cpu: shared.cpu.clone(),
                rests: shared.rests,
            })
        }),
        PageReader::Theirs(model) => {
            let ModelOfPages { tried, .. } = &**model;
            let endpoint = shared.sources.ways.as_ref()?.to_model(model);
            let background = (shared.tasks.clone(), shared.stop.clone());
            let theirs = Theirs::new(shared.db.clone(), tried.clone(), endpoint, background);
            Some(Reader::Theirs(Arc::new(theirs)))
        }
    }
}

/// Takes away what nobody needs any more, again and again until it is gone: now, and whenever a workspace was read to its end.
async fn keep_tidy(shared: &Shared, found: &Found) {
    loop {
        match tidy(shared, found).await {
            Ok(()) => shared.readers.tidy.notified().await,
            Err(error) => {
                tracing::warn!(
                    ?error,
                    "what another model has made of pages is not taken away, and the server tries again"
                );
                sleep(PATIENCE.again).await;
            }
        }
    }
}

async fn tidy(shared: &Shared, found: &Found) -> Result<(), DbError> {
    let workspaces = in_time(shared.db.all_workspaces()).await?;
    for workspace in &workspaces {
        // Each time anew: it can have been read to its end meanwhile.
        while let Some(goes) = shared.readers.goes_in(*workspace) {
            let goes = goes.sparing(&found.at_rest);
            if !in_time(shared.db.forget_other_page_readers(*workspace, &goes)).await? {
                break;
            }
        }
    }
    let of_no_use = shared.readers.of_no_use(&workspaces);
    let built_in = shared.readers.built_in();
    let ended = found.earlier.iter().filter(|it| {
        let model = match it {
            PageReader::BuiltIn => built_in.map_or(Earlier::NotOpened, Earlier::Known),
            PageReader::Theirs(model) => Earlier::Known(model.tried.made_by()),
        };
        of_no_use.contains(&model)
    });
    let ended: Vec<&PageReader> = ended.collect();
    if !ended.is_empty() {
        in_time(shared.db.end_page_readers(&ended)).await?;
    }
    // One that could not be opened has nothing in memory, so nobody has to begin anew without it.
    let was_open = |it: &&PageReader| !matches!(it, PageReader::BuiltIn) || built_in.is_some();
    if ended.iter().any(was_open) {
        shared.readers.again.notify_one();
    }
    Ok(())
}

#[cfg(test)]
#[path = "chaos_tests.rs"]
mod tests;
