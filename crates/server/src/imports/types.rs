//! What the lists of all programs have in common: an item with short words, and how many there are of each type.

use std::collections::BTreeMap;

use sha2::{Digest as _, Sha256};
use uuid::Uuid;
use zettel_api::{ImportSkip, ItemOrdinal, PropertyId, SkipCount, TypeCount};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_import::IgnoredReason;

use super::tally::{Tally, count};

/// How much of the name of a type or of an id is kept, in characters. Those that programs give are a few letters long.
const LONGEST_WORD: usize = 100;

/// How many types a report tells apart. Trilium has 17.
const MOST_TYPES: usize = 50;

/// The name of all other types.
const FURTHER_TYPES: &str = "…";

fn word(word: &str) -> String {
    word.chars().take(LONGEST_WORD).collect()
}

/// The place in the list of the item with this number.
pub(super) fn ordinal(index: usize) -> ItemOrdinal {
    ItemOrdinal(count(index))
}

/// An item whose number is still to be said.
pub(super) fn item(
    source_id: &str,
    (title, note_type): (&str, &str),
    parent: Option<ItemOrdinal>,
    (state, tally): (NewItemState, Tally),
) -> NewItem {
    NewItem {
        ordinal: ItemOrdinal(0),
        source_id: word(source_id),
        source_sum: None,
        title: title.to_owned(),
        note_type: word(note_type),
        parent,
        state,
        warnings: tally.counts(),
        raw: None,
    }
}

/// Why a file stays out that the archive has.
pub(super) fn skip_file(reason: IgnoredReason) -> ImportSkip {
    match reason {
        IgnoredReason::Symlink | IgnoredReason::SpecialFile => ImportSkip::NoFile,
        IgnoredReason::NameNotUtf8 | IgnoredReason::UnsafeName => ImportSkip::UnsafeName,
        IgnoredReason::TooLarge { .. } => ImportSkip::TooLarge,
        IgnoredReason::ExpansionTooHigh => ImportSkip::UnpacksTooFar,
    }
}

/// A name for a property in an export that nothing else has: the same whenever the same thing is asked for.
pub(super) fn property_id(ours: Uuid, theirs: &[u8]) -> PropertyId {
    let digest = Sha256::new()
        .chain_update(ours)
        .chain_update(theirs)
        .finalize();
    let mut bytes = [0; 16];
    bytes
        .iter_mut()
        .zip(digest)
        .for_each(|(to, from)| *to = from);
    PropertyId(uuid::Builder::from_custom_bytes(bytes).into_uuid())
}

/// Counts the notes of each type.
#[derive(Debug, Default)]
pub(super) struct Types {
    pub(super) importable: u32,
    skipped_by: BTreeMap<ImportSkip, u32>,
    counts: BTreeMap<String, TypeCount>,
}

impl Types {
    pub(super) fn add(&mut self, note_type: &str, skipped: Option<ImportSkip>) {
        let name = word(note_type);
        let name = match self.counts.contains_key(&name) || self.counts.len() < MOST_TYPES {
            true => name,
            false => FURTHER_TYPES.to_owned(),
        };
        let nothing = TypeCount {
            note_type: name.clone(),
            importable: 0,
            skipped: 0,
        };
        let of_type = self.counts.entry(name).or_insert(nothing);
        match skipped {
            None => {
                self.importable += 1;
                of_type.importable += 1;
            }
            Some(reason) => {
                *self.skipped_by.entry(reason).or_default() += 1;
                of_type.skipped += 1;
            }
        }
    }

    pub(super) fn skipped(&self) -> u32 {
        self.skipped_by.values().sum()
    }

    /// Those that are skipped by the reason, and all by their type.
    pub(super) fn counts(self) -> (Vec<SkipCount>, Vec<TypeCount>) {
        let skipped_by = self.skipped_by.into_iter();
        let skipped_by = skipped_by.map(|(reason, notes)| SkipCount { reason, notes });
        (skipped_by.collect(), self.counts.into_values().collect())
    }
}
