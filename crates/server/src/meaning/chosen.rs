//! Has the model read that an admin of the server has chosen, and keeps no more in memory than that takes.
//!
//! The model that comes with the server is open only while it reads, or while it still answers for another one. Otherwise its
//! memory is for the open pages, and a part of it for the numbers of more pages ([`MeaningMemory::room`]).

use std::collections::HashSet;
use std::future::pending;
use std::sync::Arc;

use tokio::time::sleep;
use zettel_db::meaning::{ModelOfPages, PageReader, PageReaders};
use zettel_db::{DbError, in_time};
use zettel_embed::Embed;
use zettel_meaning::MadeBy;

use super::opening::{self, ModelSource};
use super::queue::PATIENCE;
use super::reader::{Here, Reader};
use super::readers::{Before, State};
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
        let kept = loop {
            match set_up(shared, &mut built_in).await {
                Ok(kept) => break kept,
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
                    tokio::join!(worker::work(shared, &reader), tidy(shared, &kept));
                }
                None => pending().await,
            }
        };
        tokio::select! {
            () = reads => {}
            () = shared.readers.again.notified() => {}
        }
    }
}

/// What the database has said. Where AI is off nobody else's model is asked anything, and what it has made stays for the
/// day when AI is on again.
struct Found {
    now: PageReader,
    before: Option<PageReader>,
    kept: Vec<MadeBy>,
}

impl Found {
    fn of(readers: PageReaders, is_ai_on: bool) -> Self {
        let both = [Some(&readers.now), readers.before.as_ref()];
        let theirs = both.into_iter().flatten().filter_map(|it| match it {
            PageReader::BuiltIn => None,
            PageReader::Theirs(model) => Some(model.tried.made_by()),
        });
        let kept = theirs.collect();
        if is_ai_on {
            let PageReaders { now, before } = readers;
            return Self { now, before, kept };
        }
        Self {
            now: PageReader::BuiltIn,
            before: None,
            kept,
        }
    }

    fn needs_built_in(&self) -> bool {
        let is_built_in = |it: &PageReader| matches!(it, PageReader::BuiltIn);
        is_built_in(&self.now) || self.before.as_ref().is_some_and(is_built_in)
    }
}

type BuiltIn = Option<Arc<dyn Embed>>;

/// Gives all whose numbers are of use.
async fn set_up(shared: &Shared, built_in: &mut BuiltIn) -> Result<Vec<MadeBy>, DbError> {
    let sources = &shared.sources;
    let readers = in_time(shared.db.page_readers()).await?;
    let mut found = Found::of(readers, sources.ways.is_some());
    hold(shared, built_in, found.needs_built_in()).await;
    let now = reader(shared, built_in.as_ref(), &found.now);
    let before = found.before.as_ref();
    let before = before.and_then(|before| reader(shared, built_in.as_ref(), before));
    let Some(now) = now else {
        shared.readers.set(State::Off);
        shared.make_room(0);
        sources.beside.take(0);
        return Ok(found.kept);
    };
    found.kept.push(now.made_by());
    found.kept.extend(before.as_ref().map(Reader::made_by));
    let before = match before {
        None => None,
        Some(reader) => {
            let answers_in = in_time(shared.db.workspaces_read_by(reader.made_by())).await?;
            let answers_in: HashSet<_> = answers_in.into_iter().collect();
            Some(Before { reader, answers_in })
        }
    };
    if before.as_ref().is_some_and(|it| it.answers_in.is_empty()) {
        // The server was stopped after the last workspace, or there were no pages.
        in_time(shared.db.end_page_reader_before()).await?;
        shared.readers.again.notify_one();
    }
    // What was compared with another model until now is of no use.
    shared.forget_all();
    shared.readers.set(State::Reads { now, before });
    Ok(found.kept)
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
            let theirs = Theirs::new(tried.clone(), endpoint, background);
            Some(Reader::Theirs(Arc::new(theirs)))
        }
    }
}

/// Takes away what models have made that nobody uses any more.
async fn tidy(shared: &Shared, kept: &[MadeBy]) {
    loop {
        match in_time(shared.db.forget_other_page_readers(kept)).await {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => {
                // It is tried again when the server starts.
                tracing::warn!(
                    ?error,
                    "what another model has made of pages is not taken away"
                );
                return;
            }
        }
    }
}
