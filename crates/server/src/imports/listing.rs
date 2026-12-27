//! The list of the notes of an export, as its metadata describes them. Nothing of what is in them is read for it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use zettel_api::{
    ImportReport, ImportSkip, ImportWarning, ItemOrdinal, PageId, ReportedLabels, SkipCount,
    TypeCount,
};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_import::{
    ClonePlacement, EntryPath, Export, Note, NoteId, NoteType, RejectedNote, RejectedProblem,
    SkipReason,
};

use super::labels::{Labels, kept};
use super::tally::{Tally, count, skip};
use super::whole::own_attachments;

/// What the exporter puts beside the notes, for a browser.
const OWN_FILES: [&str; 4] = ["!!!meta.json", "index.html", "navigation.html", "style.css"];

/// What stands in the archive for a further place of a note.
const CLONE_MARK: &str = ".clone.";

/// How much of the name of a type or of an id is kept, in characters. Trilium's own are a few letters long.
const LONGEST_WORD: usize = 100;

/// How many types a report tells apart. There are 17.
const MOST_TYPES: usize = 50;

/// The name of all other types.
const FURTHER_TYPES: &str = "…";

fn word(word: &str) -> String {
    word.chars().take(LONGEST_WORD).collect()
}

/// The place in the list of the item with this number.
fn ordinal(index: usize) -> ItemOrdinal {
    ItemOrdinal(count(index))
}

/// All items of an import: the notes in the order of the export, those that have no place in it, and further places of
/// notes.
#[derive(Debug)]
pub(super) struct List<'a, R> {
    export: &'a Export<R>,
    /// What the export says wrong about notes, beside their content.
    warned: HashMap<&'a NoteId, Tally>,
}

/// What an item is about.
enum Entry<'a> {
    Note(&'a Note),
    Rejected(&'a RejectedNote),
    Clone(&'a ClonePlacement),
}

impl<'a, R> List<'a, R> {
    pub(super) fn new(export: &'a Export<R>) -> Self {
        let mut warned: HashMap<&NoteId, Tally> = HashMap::new();
        for warning in &export.tree().warnings().items {
            if let Some(note) = &warning.note {
                let tally = warned.entry(note).or_default();
                tally.add_parsed(&warning.warning, 1);
            }
        }
        Self { export, warned }
    }

    pub(super) fn count(&self) -> usize {
        let tree = self.export.tree();
        tree.notes().len() + tree.rejected().len() + tree.clones().len()
    }

    fn entry(&self, index: usize) -> Option<Entry<'a>> {
        let tree = self.export.tree();
        if let Some(note) = tree.notes().get(index) {
            return Some(Entry::Note(note));
        }
        let index = index - tree.notes().len();
        if let Some(note) = tree.rejected().get(index) {
            return Some(Entry::Rejected(note));
        }
        let index = index - tree.rejected().len();
        tree.clones().get(index).map(Entry::Clone)
    }

    /// Whether no text was exported as HTML, but some in another format.
    pub(super) fn is_in_wrong_format(&self) -> bool {
        let texts = self.export.tree().notes().iter();
        let mut texts = texts
            .filter(|note| note.note_type == NoteType::Text)
            .peekable();
        let is_wrong = |note: &Note| {
            let reason = self.export.skip_reason(&note.id);
            matches!(reason, Some(SkipReason::UnsupportedFormat { .. }))
        };
        texts.peek().is_some() && texts.all(is_wrong)
    }

    fn parent(&self, note: Option<&NoteId>) -> Option<ItemOrdinal> {
        self.export.tree().place(note?).map(ordinal)
    }

    /// The nearest note above this one that becomes a page.
    fn page_above(&self, note: &'a Note) -> Option<&'a NoteId> {
        let above = |id: &'a NoteId| self.export.tree().note(id)?.parent.as_ref();
        let mut above = std::iter::successors(note.parent.as_ref(), |id| above(id));
        above.find(|id| self.export.skip_reason(id).is_none())
    }

    /// Some of the items. `raw` is what the export says of those that are notes.
    pub(super) fn items(&self, range: Range<usize>, raw: Vec<String>) -> Vec<NewItem> {
        let mut raw = raw.into_iter();
        let items = range.filter_map(|index| {
            Some(match self.entry(index)? {
                Entry::Note(note) => NewItem {
                    ordinal: ordinal(index),
                    raw: raw.next(),
                    ..self.note(note)
                },
                Entry::Rejected(note) => NewItem {
                    ordinal: ordinal(index),
                    ..self.rejected(note)
                },
                Entry::Clone(clone) => NewItem {
                    ordinal: ordinal(index),
                    ..self.further_place(clone)?
                },
            })
        });
        items.collect()
    }

    fn note(&self, note: &'a Note) -> NewItem {
        let mut tally = self.warned.get(&note.id).cloned().unwrap_or_default();
        let (parent, state) = match self.export.skip_reason(&note.id) {
            Some(reason) => (note.parent.as_ref(), NewItemState::Skipped(skip(&reason))),
            None => {
                let parent = self.page_above(note);
                if parent != note.parent.as_ref() {
                    tally.once(ImportWarning::ParentNotImported);
                }
                if note.prefix.as_ref().is_some_and(|it| !it.trim().is_empty()) {
                    tally.once(ImportWarning::PrefixLeftOut);
                }
                Labels::check(note, &mut tally);
                (parent, self.pending(note))
            }
        };
        item(
            note.id.as_str(),
            (&note.title, &note.note_type),
            self.parent(parent),
            (state, tally),
        )
    }

    fn pending(&self, note: &Note) -> NewItemState {
        let archive = self.export.archive();
        let attachments = own_attachments(note).filter_map(|attachment| {
            let size = archive.size_of(attachment.data_file.as_ref()?)?;
            Some((attachment.id.to_string(), size))
        });
        NewItemState::Pending {
            page: PageId::generate(),
            attachments: attachments.collect(),
        }
    }

    fn rejected(&self, note: &RejectedNote) -> NewItem {
        let reason = match note.problem {
            RejectedProblem::InvalidId => ImportSkip::InvalidId,
            RejectedProblem::DuplicateId => ImportSkip::DuplicateId,
            RejectedProblem::CloneWithoutOriginal => ImportSkip::CloneWithoutOriginal,
            RejectedProblem::SharedFile => ImportSkip::SharedFile,
        };
        item(
            &note.id,
            (&note.title, &note.note_type),
            self.parent(note.parent.as_ref()),
            (NewItemState::Skipped(reason), Tally::default()),
        )
    }

    fn further_place(&self, clone: &ClonePlacement) -> Option<NewItem> {
        let original = self.export.tree().note(&clone.note)?;
        let of = self.parent(Some(&clone.note))?;
        Some(item(
            clone.note.as_str(),
            (&original.title, &original.note_type),
            self.parent(clone.parent.as_ref()),
            (NewItemState::CloneOf(of), Tally::default()),
        ))
    }

    /// The report, as far as the list says it: how many files and links there are is found out when the notes are read.
    pub(super) fn report(&self) -> ImportReport {
        let tree = self.export.tree();
        let mut types = Types::default();
        let mut labels = Labels::default();
        for note in tree.notes() {
            let reason = self.export.skip_reason(&note.id);
            types.add(&note.note_type, reason.as_ref().map(skip));
            if reason.is_none() {
                labels.add(note);
            }
        }
        for note in tree.rejected() {
            if let NewItemState::Skipped(reason) = self.rejected(note).state {
                types.add(&note.note_type, Some(reason));
            }
        }
        let others = labels.others;
        let (tags, left_out) = labels.most_used();
        ImportReport {
            notes_in_export: count(tree.note_count()),
            importable: types.importable,
            skipped: types.skipped_by.values().sum(),
            skipped_by: types
                .skipped_by
                .into_iter()
                .map(|(reason, notes)| SkipCount { reason, notes })
                .collect(),
            clones: count(tree.clones().len()),
            files: 0,
            unlinked_attachments: 0,
            copied_attachments: 0,
            unresolved_links: 0,
            kept_attributes: kept(others, left_out),
            record_mib: 0,
            by_type: types.counts.into_values().collect(),
            labels: ReportedLabels::Shown { tags },
            warnings: self.about_the_export().totals(0),
        }
    }

    fn about_the_export(&self) -> Tally {
        let warnings = self.export.tree().warnings();
        let mut tally = Tally::default();
        for warning in warnings.items.iter().filter(|it| it.note.is_none()) {
            tally.add_parsed(&warning.warning, 1);
        }
        tally.add(ImportWarning::Truncated, warnings.omitted);
        let ignored = self.export.archive().ignored();
        tally.add(ImportWarning::UnusableEntry, ignored.len());
        tally.add(ImportWarning::UnknownFile, unknown_files(self.export));
        tally
    }
}

fn item(
    source_id: &str,
    (title, note_type): (&str, &NoteType),
    parent: Option<ItemOrdinal>,
    (state, tally): (NewItemState, Tally),
) -> NewItem {
    NewItem {
        ordinal: ItemOrdinal(0),
        source_id: word(source_id),
        title: title.to_owned(),
        note_type: word(note_type.as_str()),
        parent,
        state,
        warnings: tally.counts(),
        raw: None,
    }
}

/// Counts the notes of each type.
#[derive(Debug, Default)]
struct Types {
    importable: u32,
    skipped_by: BTreeMap<ImportSkip, u32>,
    counts: BTreeMap<String, TypeCount>,
}

impl Types {
    fn add(&mut self, note_type: &NoteType, skipped: Option<ImportSkip>) {
        let name = word(note_type.as_str());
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
}

/// How many files there are that no note has, and that the exporter does not put there itself.
fn unknown_files<R>(export: &Export<R>) -> usize {
    let notes = export.tree().notes().iter();
    let known = notes.flat_map(|note| {
        let attachments = note.attachments.iter();
        let attachments = attachments.filter_map(|attachment| attachment.data_file.as_ref());
        note.data_file.iter().chain(attachments)
    });
    let known: HashSet<&EntryPath> = known.collect();
    let is_unknown = |path: &&EntryPath| {
        let name = path.as_str();
        !known.contains(path) && !OWN_FILES.contains(&name) && !name.contains(CLONE_MARK)
    };
    export.archive().paths().filter(is_unknown).count()
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
