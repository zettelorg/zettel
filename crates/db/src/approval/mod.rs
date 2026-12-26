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
mod tell_text;

use std::fmt::Debug;

use zettel_api::ApiErrorCode;

pub use deed::{
    Change, Deed, Hidden, InGroup, Label, Mark, Named, Opens, Place, Readers, Returned, Shift,
    Tagged, Thing, Who,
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
    /// The id of what is new.
    made: Option<Uuid>,
    purpose: Purpose,
}

/// What a transaction is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Purpose {
    #[default]
    ToChange,
    /// Only to find out whether somebody agrees to what is done after it.
    ToAsk,
}

impl WorkspaceTx {
    pub(crate) fn needs_approval(&self) -> bool {
        self.scope().needs_approval()
    }

    fn tell(&mut self, deed: Deed) {
        self.told().deed = Some(deed);
    }

    /// Says that this transaction is not the change that it tells about.
    pub(crate) fn only_asks(&mut self) {
        self.told().purpose = Purpose::ToAsk;
    }

    /// Says what the id of something new is, for the line about a change by a program.
    pub(crate) fn tell_made(&mut self, id: Uuid) {
        self.told().made = Some(id);
    }
}

/// The last thing before a commit: asks whether it may be, and writes down that it was.
pub(crate) async fn conclude(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    let Told {
        deed,
        made,
        purpose,
    } = std::mem::take(tx.told());
    tx.scope().approves(deed.as_ref())?;
    match purpose {
        Purpose::ToChange => note_done(tx, made).await,
        Purpose::ToAsk => Ok(()),
    }
}

impl Refusal {
    /// For a change that its [`Approver`] did not agree to.
    pub const NOT_APPROVED: Self = Self::new(
        ApiErrorCode::Conflict,
        "this is not what was approved, so nothing was changed",
    );
}
