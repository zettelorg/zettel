//! Somebody has to approve what a transaction does before it is committed, knowing what that is.
//!
//! An AI client asks a person before it changes something, and shows them words. Whether those words are true
//! can only be said here: what a change does to the people who read a page is known once it is made, and it
//! is still undone if nobody agrees. So the change is made, looked at ([`Deed`]), and committed only if the
//! [`Approver`] of its [`Scope`](crate::Scope) agrees. Nobody can change anything in between, because the
//! transaction holds the lock of the workspace.
//!
//! A function that writes calls the ones in `tell.rs`, which cost nothing if nobody has to approve. One that
//! forgets it cannot commit for whoever does.

mod deed;
mod measure;
mod tell;

use std::fmt::Debug;

use zettel_api::{ApiErrorCode, Made};

pub use deed::{
    Change, Deed, Hidden, InGroup, Label, Mark, Named, Opens, Place, Readers, Returned, Shift,
    Thing, Who,
};
pub(crate) use tell::{Doomed, Turn, hides_some_below};

use uuid::Uuid;

use crate::tenancy::note_done;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// Decides whether a change goes through, from what it does.
pub trait Approver: Debug + Send + Sync {
    /// Called once for each attempt to commit, before it. After `false` nothing has happened.
    fn approves(&self, deed: &Deed) -> bool;

    /// How the title of a page, or the name of a space, looks to whoever approves. If two in one place look
    /// the same, the deed says which one it is ([`Mark`]).
    fn look_of_title(&self, title: &str) -> String;

    /// The same for the name of a group.
    fn look_of_name(&self, name: &str) -> String;
}

/// What a transaction does, as far as the functions that write have said it.
#[derive(Debug, Default)]
pub(crate) struct Told {
    deed: Option<Deed>,
    made: Option<Made>,
    /// What the change is about, where its address does not name it.
    subject: Option<Uuid>,
}

impl WorkspaceTx {
    pub(crate) fn needs_approval(&self) -> bool {
        self.scope().needs_approval()
    }

    fn tell(&mut self, deed: Deed) {
        self.told().deed = Some(deed);
    }

    /// Says what is new, for the line about a change by a program, and for whoever asks for the same change
    /// a second time.
    pub(crate) fn tell_made(&mut self, made: Made) {
        self.told().made = Some(made);
    }

    /// Says what the change is about, for the line about a change by a program.
    pub(crate) fn tell_subject(&mut self, id: Uuid) {
        self.told().subject = Some(id);
    }
}

/// The last thing before a commit: asks whether it may be, and writes down that it was.
/// Returns what is new.
pub(crate) async fn conclude(tx: &mut WorkspaceTx) -> Result<Option<Made>, DbError> {
    let told = std::mem::take(tx.told());
    tx.scope().approves(told.deed.as_ref())?;
    note_done(tx, told.made.map(Made::id).or(told.subject)).await?;
    Ok(told.made)
}

impl Refusal {
    /// For a change that its [`Approver`] did not agree to.
    pub const NOT_APPROVED: Self = Self::new(
        ApiErrorCode::Conflict,
        "this is not what was approved, so nothing was changed",
    );
}
