//! What a transaction says about itself: what it made, and what it is about. It is written down with the change, for
//! the owner of the token of a program, and for whoever asks for the same change a second time.

use uuid::Uuid;
use zettel_api::Made;

use super::WorkspaceTx;
use crate::DbError;
use crate::tenancy::note_done;

/// What the functions that write have said so far.
#[derive(Debug, Default)]
pub(super) struct Told {
    made: Option<Made>,
    /// What the change is about, where its address does not name it.
    subject: Option<Uuid>,
}

impl WorkspaceTx {
    /// Says what is new, for the line about a change by a program, and for whoever asks for the same change
    /// a second time.
    pub(crate) fn tell_made(&mut self, made: Made) {
        self.told.made = Some(made);
    }

    /// Says what the change is about, for the line about a change by a program.
    pub(crate) fn tell_subject(&mut self, id: Uuid) {
        self.told.subject = Some(id);
    }
}

/// Before a commit: writes down that the change was made, and returns what is new.
pub(super) async fn conclude(tx: &mut WorkspaceTx) -> Result<Option<Made>, DbError> {
    let Told { made, subject } = std::mem::take(&mut tx.told);
    note_done(tx, subject.or(made.map(Made::id))).await?;
    Ok(made)
}
