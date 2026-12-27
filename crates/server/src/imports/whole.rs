//! The pages with everything that is in a note. The analysis makes them as well, to see what they lack.

use std::collections::HashSet;
use std::io::{Read, Seek};

use zettel_api::{ItemOrdinal, PageTitle};
use zettel_import::{Attachment, ConvertedNote, Export, ImportError, LossKind, Note, NoteId};

use super::blocks::{Surroundings, Unfit, page};
use super::parts::{Part, Space, parts};
use super::session::{Around, Session};
use super::tally::Tally;

/// What Trilium keeps with a note for itself, and makes again when it needs it.
const OWN_ROLES: [&str; 3] = ["coverImage", "favicon", "viewConfig"];

/// The attachments of a note that somebody would miss.
pub(super) fn own_attachments(note: &Note) -> impl Iterator<Item = &Attachment> {
    let attachments = note.attachments.iter();
    attachments.filter(|attachment| !OWN_ROLES.contains(&&*attachment.role))
}

/// Why there are none.
#[derive(Debug, thiserror::Error)]
pub(super) enum NoPages {
    /// The content cannot be on pages of this server.
    #[error("the note does not fit on pages")]
    Unfit,
    /// Try again with more memory, if there is any.
    #[error("there is less memory than the note takes")]
    NoRoom,
    #[error(transparent)]
    Export(#[from] ImportError),
}

impl From<Unfit> for NoPages {
    fn from(unfit: Unfit) -> Self {
        match unfit {
            Unfit::TooLarge => Self::Unfit,
            Unfit::NoRoom => Self::NoRoom,
        }
    }
}

#[derive(Debug)]
pub(super) struct Whole {
    pub(super) parts: Vec<Part>,
    /// Whether none of the content was there to be read.
    pub(super) is_lost: bool,
    pub(super) tally: Tally,
}

/// Whether none of a note's content was there to be read.
fn is_lost(converted: &ConvertedNote) -> bool {
    let losses = converted.losses.iter().map(|loss| loss.kind);
    let mut losses =
        losses.filter(|kind| matches!(kind, LossKind::DamagedContent | LossKind::MissingContent));
    losses.next().is_some()
}

/// How work on a note is limited.
#[derive(Clone, Copy)]
pub(super) struct Bounds<'a> {
    /// How much memory it may take.
    pub(super) room: usize,
    /// Whether nobody asks for the result any more.
    pub(super) is_over: &'a dyn Fn() -> bool,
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

/// Makes the pages of a note. `unlinked` says which of its attachments go at the end.
pub(super) fn whole<R: Read + Seek>(
    session: &mut Session<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    bounds: Bounds<'_>,
) -> Result<Whole, NoPages> {
    let has_all = has_all(session, bounds);
    match try_whole(session, ordinal, unlinked, bounds) {
        Err(NoPages::NoRoom) if has_all => Err(NoPages::Unfit),
        made => made,
    }
}

fn try_whole<R: Read + Seek>(
    session: &mut Session<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    bounds: Bounds<'_>,
) -> Result<Whole, NoPages> {
    let note = session.note(ordinal).ok_or(NoPages::Unfit)?;
    let id = note.id.clone();
    let converted = convert(&mut session.export, &id, bounds.room)?.ok_or(NoPages::Unfit)?;
    let note = session.note(ordinal).ok_or(NoPages::Unfit)?;
    let mut draft = page(
        &converted.document,
        chosen(note, unlinked),
        surroundings(session, &around(session), bounds.room / 3),
    )?;
    let mut tally = Tally::of(&converted);
    let is_lost = is_lost(&converted);
    // Nobody needs it any more, and it is as large as the pages.
    drop(converted);
    tally.add_all(&std::mem::take(&mut draft.tally));
    let title = PageTitle::nearest(&note.title);
    Ok(Whole {
        parts: parts(
            draft,
            &title,
            &mut tally,
            (space(session, bounds), bounds.is_over),
        )?,
        is_lost,
        tally,
    })
}

pub(super) fn space<R>(session: &Session<R>, bounds: Bounds<'_>) -> Space {
    Space {
        room: bounds.room,
        is_all: has_all(session, bounds),
        most_of_page: session.most_of_page,
    }
}

/// Whether this server will never have more memory for a note.
fn has_all<R>(session: &Session<R>, bounds: Bounds<'_>) -> bool {
    session.is_all && bounds.room >= session.room
}

pub(super) fn around<R>(session: &Session<R>) -> Around<'_> {
    Around {
        tree: session.export.tree(),
        places: &session.places,
    }
}

pub(super) fn surroundings<'a, R>(
    session: &Session<R>,
    around: &'a Around<'_>,
    room: usize,
) -> Surroundings<'a> {
    Surroundings {
        notes: around,
        max_file_bytes: session.max_file_bytes,
        room,
    }
}

/// These attachments of a note.
pub(super) fn chosen<'n>(
    note: &'n Note,
    ids: &'n [String],
) -> impl Iterator<Item = &'n Attachment> {
    let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let own = own_attachments(note);
    own.filter(move |attachment| ids.contains(attachment.id.as_str()))
}
