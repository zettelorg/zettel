//! What a transaction says about itself: what it made, and what it is about. It is written down with the change, for
//! the owner of the token of a program, and for whoever asks for the same change a second time.

use uuid::Uuid;
use zettel_api::{Made, SeveralPages};

use super::WorkspaceTx;
use crate::DbError;
use crate::tenancy::note_done;

/// What a change is about, for the line about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subject {
    One(Uuid),
    /// So many pages, which are more than one. The line has no room for their names.
    Pages(usize),
}

impl From<&SeveralPages> for Subject {
    fn from(pages: &SeveralPages) -> Self {
        match pages.only() {
            Some(page) => Self::One(page.0),
            None => Self::Pages(pages.as_slice().len()),
        }
    }
}

/// What the functions that write have said so far.
#[derive(Debug, Default)]
pub(super) struct Told {
    made: Option<Made>,
    /// Where the address of the change does not say it.
    subject: Option<Subject>,
}

impl WorkspaceTx {
    /// Says what is new, for the line about a change by a program, and for whoever asks for the same change
    /// a second time.
    pub(crate) fn tell_made(&mut self, made: Made) {
        self.told.made = Some(made);
    }

    /// Says what the change is about, for the line about a change by a program.
    pub(crate) fn tell_subject(&mut self, id: Uuid) {
        self.told.subject = Some(Subject::One(id));
    }

    /// Says which pages a change of several is about. The address names none of them, and the line about the change names the
    /// page if it is only one.
    pub(crate) fn tell_pages(&mut self, pages: &SeveralPages) {
        self.told.subject = Some(pages.into());
    }
}

/// Before a commit: writes down that the change was made, and returns what is new.
pub(super) async fn conclude(tx: &mut WorkspaceTx) -> Result<Option<Made>, DbError> {
    let Told { made, subject } = std::mem::take(&mut tx.told);
    note_done(tx, subject.or(made.map(|made| Subject::One(made.id())))).await?;
    Ok(made)
}
