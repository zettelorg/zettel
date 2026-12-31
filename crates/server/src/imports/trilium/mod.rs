//! What an import asks of an export of Trilium: see [`Source`](super::source::Source).

mod copies;
mod listing;

use std::collections::HashSet;
use std::io::{Read, Seek};
use std::ops::Range;

use zettel_api::{ItemOrdinal, PageId, PageTitle, TagName};
use zettel_db::imports::NewItem;
use zettel_import::{
    Attachment, ConvertedNote, Document, EntryPath, Export, ImportError, LossKind, Note, NoteId,
    NoteTree, NoteType,
};

pub(super) use self::copies::copies;
pub(super) use self::listing::List;
use super::blocks::{Draft, Neighbours, Surroundings, Unfit, page};
use super::labels::Labelled;
use super::parts::Extras;
use super::session::{Places, index};
use super::source::{Beside, Content, IsOver, NextItems};
use super::tally::Tally;
use super::whole::NoPages;

/// What Trilium keeps with a note for itself, and makes again when it needs it.
const OWN_ROLES: [&str; 3] = ["coverImage", "favicon", "viewConfig"];

/// The attachments of a note that somebody would miss.
fn own_attachments(note: &Note) -> impl Iterator<Item = &Attachment> {
    let attachments = note.attachments.iter();
    attachments.filter(|attachment| !OWN_ROLES.contains(&&*attachment.role))
}

pub(super) fn note<R>(export: &Export<R>, ordinal: ItemOrdinal) -> Option<&Note> {
    export.tree().notes().get(index(ordinal))
}

/// Some of the items, with what the export says of those that are notes.
pub(super) fn items<R: Read + Seek>(
    export: &mut Export<R>,
    range: Range<usize>,
    is_over: IsOver<'_>,
) -> Result<Vec<NewItem>, ImportError> {
    let notes = export.tree().notes().len();
    let raw = export.raw_notes(range.start.min(notes)..range.end.min(notes))?;
    Ok(List::new(export).items(range, raw, is_over))
}

/// The next notes to list, and how long what the export says of them is.
pub(super) fn next_items<R>(
    export: &Export<R>,
    listed: usize,
    (most, most_raw): (usize, usize),
) -> NextItems {
    let all = List::new(export).count();
    let notes = export.tree().notes();
    let mut end = listed;
    let mut raw_bytes = 0;
    for note in notes.get(listed..).unwrap_or_default().iter().take(most) {
        let length = usize::try_from(note.raw_bytes).unwrap_or(usize::MAX);
        if end > listed && raw_bytes + length > most_raw {
            let range = listed..end;
            return NextItems { range, raw_bytes };
        }
        end += 1;
        raw_bytes += length;
    }
    // Those that are no notes in the tree have nothing of the kind.
    if end >= notes.len() {
        end = all.min(listed + most).max(end);
    }
    let range = listed..end;
    NextItems { range, raw_bytes }
}

/// The labels of a note without a value, and how many other attributes it has.
pub(super) fn labelled(note: &Note) -> Labelled {
    let mut labelled = Labelled::default();
    labelled.others = usize::try_from(note.other_attributes).unwrap_or(usize::MAX);
    for label in &note.labels {
        match TagName::try_from(label.to_string()) {
            Ok(label) => labelled.add(label, None),
            Err(_no_name) => labelled.others += 1,
        }
    }
    labelled
}

/// The text of a note, if it has any.
pub(super) fn text(note: &Note) -> Option<&EntryPath> {
    let has_text = !matches!(note.note_type, NoteType::File | NoteType::Image);
    note.data_file.as_ref().filter(|_| has_text)
}

pub(super) fn know<R>(export: &mut Export<R>, places: &Places) {
    let ids = places.earlier_ids();
    let ids = ids.filter_map(|id| NoteId::parse(id).ok());
    export.know(ids.collect::<HashSet<_>>());
}

/// Where the links in the notes of an export lead.
pub(super) struct Around<'a> {
    pub(super) tree: &'a NoteTree,
    pub(super) places: &'a Places,
}

impl Around<'_> {
    fn ordinal(&self, note: &NoteId) -> Option<ItemOrdinal> {
        u32::try_from(self.tree.place(note)?).ok().map(ItemOrdinal)
    }
}

impl Neighbours for Around<'_> {
    fn page(&self, note: &NoteId) -> Option<PageId> {
        match self.ordinal(note) {
            Some(ordinal) => self.places.page(ordinal),
            None => self.places.earlier(note.as_str()),
        }
    }

    fn title(&self, note: &NoteId) -> Option<PageTitle> {
        let note = self.tree.note(note)?;
        Some(PageTitle::nearest(&note.title))
    }
}

/// `None` if the note cannot be imported any more. The limits of the server may be lower than they were.
fn convert<R: Read + Seek>(
    export: &mut Export<R>,
    id: &NoteId,
    room: usize,
) -> Result<Option<ConvertedNote>, NoPages> {
    match export.convert_within(id, room) {
        Ok(converted) => Ok(Some(converted)),
        Err(ImportError::NotImportable { .. } | ImportError::UnknownNote { .. }) => Ok(None),
        Err(ImportError::NoRoom { .. }) => Err(NoPages::NoRoom),
        Err(error) => Err(error.into()),
    }
}

/// Whether none of a note's content was there to be read.
fn is_lost(converted: &ConvertedNote) -> bool {
    let losses = converted.losses.iter().map(|loss| loss.kind);
    let mut losses =
        losses.filter(|kind| matches!(kind, LossKind::DamagedContent | LossKind::MissingContent));
    losses.next().is_some()
}

/// These attachments of a note.
fn chosen<'n>(note: &'n Note, ids: &'n [String]) -> impl Iterator<Item = &'n Attachment> {
    let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let own = own_attachments(note);
    own.filter(move |attachment| ids.contains(attachment.id.as_str()))
}

fn draft<R>(
    export: &Export<R>,
    document: &Document,
    (ordinal, unlinked): (ItemOrdinal, &[String]),
    beside: Beside<'_>,
) -> Result<Draft, Unfit> {
    let note = note(export, ordinal).ok_or(Unfit::TooLarge)?;
    let around = Around {
        tree: export.tree(),
        places: beside.places,
    };
    let surroundings = Surroundings {
        notes: &around,
        max_file_bytes: beside.max_file_bytes,
        room: beside.room / 3,
    };
    page(document, chosen(note, unlinked), surroundings)
}

pub(super) fn content<R: Read + Seek>(
    export: &mut Export<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<Content, NoPages> {
    let note = note(export, ordinal).ok_or(NoPages::Unfit)?;
    let id = note.id.clone();
    let converted = convert(export, &id, beside.room)?.ok_or(NoPages::Unfit)?;
    Ok(Content {
        draft: draft(export, &converted.document, (ordinal, unlinked), beside)?,
        extras: Extras::default(),
        tally: Tally::of(&converted),
        is_lost: is_lost(&converted),
    })
}

pub(super) fn without_content<R>(
    export: &Export<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<Draft, Unfit> {
    draft(export, &Document::default(), (ordinal, unlinked), beside)
}
