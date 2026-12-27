//! Exports in memory, for tests.

use std::collections::HashMap;
use std::io::Cursor;

use anyhow::{Context as _, Result};
use sha2::{Digest as _, Sha256};
use zettel_api::{ImportReport, ItemOrdinal, WarningCount};
use zettel_db::imports::{ImportPlaces, NewItem, NewItemState, NotePlace, ReadNote, UnreadNote};
use zettel_import::Export;

use super::archive::limits;
use super::listing::List;
use super::reading::read_some;
use super::session::{Places, Session};
use super::whole::Bounds;

pub(super) type InMemory = Session<Cursor<Vec<u8>>>;

const MIB: usize = 1 << 20;
const MOST_FILE: u64 = 256 << 20;

/// An export, with a page for each note that gets one.
pub(super) fn session(zip: Vec<u8>) -> Result<InMemory> {
    let export = Export::open(Cursor::new(zip), &limits(MOST_FILE, 128 * MIB))?;
    let list = List::new(&export);
    let (mut places, mut ids) = (Vec::new(), Vec::new());
    for item in list.items(0..export.tree().notes().len(), Vec::new()) {
        if let NewItemState::Pending { page, .. } = item.state {
            ids.push(item.source_id);
            places.push(NotePlace {
                ordinal: item.ordinal,
                page,
                parent: item.parent,
            });
        }
    }
    let stored = ImportPlaces {
        places,
        fingerprint: Sha256::digest(ids.join(" ")).to_vec(),
    };
    Ok(Session {
        places: Places::new(export.tree(), stored, Vec::new())?,
        export,
        max_file_bytes: MOST_FILE,
        room: 512 * MIB,
        is_all: true,
        most_of_page: usize::MAX,
    })
}

/// All that an analysis finds in an export.
pub(super) struct Found {
    pub(super) items: Vec<NewItem>,
    pub(super) report: ImportReport,
    read: HashMap<ItemOrdinal, ReadNote>,
}

impl Found {
    pub(super) fn is_hopeless(&self, item: &NewItem) -> bool {
        self.read
            .get(&item.ordinal)
            .is_some_and(|it| it.is_hopeless)
    }

    pub(super) fn read(&self, item: &NewItem) -> Option<&ReadNote> {
        self.read.get(&item.ordinal)
    }

    pub(super) fn warnings(&self, item: &NewItem) -> Vec<WarningCount> {
        let read = self.read(item).map(|it| &it.warnings);
        read.unwrap_or(&item.warnings).clone()
    }
}

pub(super) fn read(zip: Vec<u8>) -> Result<Found> {
    let mut session = session(zip)?;
    let raw = session
        .export
        .raw_notes(0..session.export.tree().notes().len())?;
    let list = List::new(&session.export);
    let (items, report) = (list.items(0..list.count(), raw), list.report());
    let unread = items
        .iter()
        .filter(|item| matches!(item.state, NewItemState::Pending { .. }));
    let unread = unread.map(|item| UnreadNote {
        ordinal: item.ordinal,
        warnings: item.warnings.clone(),
    });
    let unread: Vec<_> = unread.collect();
    let bounds = Bounds {
        room: session.room,
        is_over: &|| false,
    };
    let mut read = HashMap::new();
    while read.len() < unread.len() {
        let rest = unread.get(read.len()..).context("too many")?;
        let some = read_some(&mut session, rest, bounds)?;
        read.extend(some.into_iter().map(|note| (note.ordinal, note)));
    }
    Ok(Found {
        items,
        report,
        read,
    })
}
