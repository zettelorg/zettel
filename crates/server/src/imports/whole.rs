//! The pages with everything that is in a note. The analysis makes them as well, to see what they lack.

use std::io::{Read, Seek};

use zettel_api::ItemOrdinal;
use zettel_import::ImportError;

use super::blocks::{Draft, Unfit};
use super::formulas;
use super::parts::{Extras, Part, Space, parts};
use super::session::Session;
use super::source::Content;
use super::tally::Tally;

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

impl NoPages {
    /// A reader that has too little memory says so as an error.
    pub(super) fn of(error: ImportError) -> Self {
        match matches!(error, ImportError::NoRoom { .. }) {
            true => Self::NoRoom,
            false => Self::Export(error),
        }
    }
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

/// How work on a note is limited.
#[derive(Clone, Copy)]
pub(super) struct Bounds<'a> {
    /// How much memory it may take.
    pub(super) room: usize,
    /// Whether nobody asks for the result any more.
    pub(super) is_over: &'a dyn Fn() -> bool,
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
    let is_all = has_all(session, bounds);
    let (export, beside) = session.split((bounds.room, is_all));
    let Content {
        mut draft,
        extras,
        mut tally,
        is_lost,
    } = export.content(ordinal, unlinked, beside)?;
    // What was a page here has those that it had.
    if !draft.was_a_page {
        formulas::check(&mut draft);
    }
    tally.add_all(&std::mem::take(&mut draft.tally));
    let parts = divided(session, ordinal, (draft, extras), (&mut tally, bounds))?;
    Ok(Whole {
        parts,
        is_lost,
        tally,
    })
}

/// The pages that a note becomes with this on them.
pub(super) fn divided<R>(
    session: &Session<R>,
    ordinal: ItemOrdinal,
    (draft, extras): (Draft, Extras),
    (tally, bounds): (&mut Tally, Bounds<'_>),
) -> Result<Vec<Part>, Unfit> {
    let title = session.export.title(ordinal).ok_or(Unfit::TooLarge)?;
    let around = (space(session, bounds), bounds.is_over);
    let mut parts = parts(draft, &title, tally, around)?;
    extras.put_on(&mut parts);
    Ok(parts)
}

fn space<R>(session: &Session<R>, bounds: Bounds<'_>) -> Space {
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
