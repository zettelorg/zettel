//! What is on a page: a document, kept as one snapshot and a log of the updates after it.
//!
//! `zettel-collab` decides what is saved and when, and the types here that say so are its own. This module
//! stores it. Two rules hold everywhere:
//!
//! - **Whoever writes shows a [`Writer`].** Only one start of a server has the right to, the newest. Each
//!   transaction that writes reads `server_writer` again `FOR SHARE` and compares, so a server that lost its
//!   place without knowing it cannot commit.
//! - **A [`BodyRef`] comes from somebody who may see the page**, or from the database itself. So no room can
//!   be open for a page that nobody was allowed to open.
//!
//! What is written here takes no lock of the workspace: an import, or a move of a thousand pages, must not
//! keep anybody's text from being saved. The locks come in this order: `server_writer`, the page's row in
//! `pages`, `page_doc`. A page in a save that somebody else has locked is left out, so there is no order among
//! those. [`seed_body`] and [`Db::recover_body`](crate::Db::recover_body) are the two that write in a
//! transaction of the workspace, whose locks come before all of these.
//!
//! It is written on connections of its own, so that requests cannot keep it waiting, and read on theirs: a
//! hundred people who open pages must not keep others' text from being saved either. That includes the empty
//! row that a page gets when it is first opened.
//!
//! **Nobody here asks whether somebody may do this, or has agreed to it**, but those two, whose transactions
//! ask when they are committed. Whoever calls one of the others has asked before, with
//! [`Db::agree_to_text`](crate::Db::agree_to_text). For an edit that is before it goes to the room. A batch has the text of several people in
//! it, and none of it may be thrown away because of what one of them was not to do.

mod agree;
mod behind;
mod catch_up;
mod cleanup;
mod column;
mod damage;
mod history;
mod inspect;
mod json;
mod links;
mod lock;
mod looking;
mod notes;
mod open;
mod projection;
mod revisions;
mod rows;
mod salvage;
mod save;
mod seed;
mod sessions;
mod size;
mod snapshot;
mod start_over;
mod thinning;
mod told;
mod writer;

pub use agree::{Beginning, TextChange};
pub use behind::{Behind, Needs};
pub use catch_up::LogPage;
pub(crate) use column::{generation_column, seq_column};
pub use damage::{Damage, DamagedBody};
pub use history::{PageHistory, StoredVersion, VersionText};
pub use inspect::{FollowUp, Inspected};
pub(crate) use json::read_blocks;
pub(crate) use links::names_of_people;
pub(crate) use lock::known_migrations;
pub use lock::{ServerLock, TakenBack};
pub use open::{Opened, ReadBody};
pub use projection::{PROJECTOR_VERSION, PageContent, ProjectedBody, Projection};
pub use revisions::{Kept, NewRevision};
pub use save::SaveError;
pub(crate) use seed::seed_bodies;
pub use seed::{FirstBody, seed_body};
pub use snapshot::NewSnapshot;
pub use start_over::{NewBody, Recovery, Restart};
pub(crate) use told::Told;
pub use writer::{Fenced, Started, Writer, migrate, start};

use zettel_api::{PageId, WorkspaceId};
use zettel_collab::{BodyId, Generation};

use crate::{PageAccess, Scope};

/// The body of a page that somebody was allowed to open.
///
/// Only [`PageAccess::body`] and this crate make one. The first of these two compiles, so nothing but the
/// private fields can be what is wrong with the second.
///
/// ```
/// # use zettel_api::PageId;
/// # use zettel_db::body::BodyRef;
/// fn which(body: BodyRef) -> PageId {
///     body.page_id()
/// }
/// ```
///
/// ```compile_fail,E0451
/// # use zettel_api::PageId;
/// # use zettel_db::body::BodyRef;
/// fn forge(body: BodyRef, page: PageId) -> BodyRef {
///     BodyRef { page, ..body }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BodyRef {
    workspace: WorkspaceId,
    page: PageId,
}

impl BodyRef {
    /// Of a page that a row of the workspace names.
    pub(crate) const fn of(workspace: WorkspaceId, page: PageId) -> Self {
        Self { workspace, page }
    }

    /// Of a page that a query for `scope` has found.
    pub(crate) fn found(scope: &Scope, page: PageId) -> Self {
        Self {
            workspace: scope.workspace_id(),
            page,
        }
    }

    #[must_use]
    pub fn workspace_id(self) -> WorkspaceId {
        self.workspace
    }

    #[must_use]
    pub fn page_id(self) -> PageId {
        self.page
    }

    /// One of the documents that the page has had.
    #[must_use]
    pub fn at(self, generation: Generation) -> BodyId {
        BodyId {
            workspace: self.workspace,
            page: self.page,
            generation,
        }
    }
}

impl PageAccess {
    /// The body of this page, for whoever serves the reader. It says nothing about what they may do with
    /// it, nor whether they still may.
    #[must_use]
    pub fn body(&self) -> BodyRef {
        BodyRef::found(self.scope(), self.page_id())
    }
}
