//! What search, backlinks and plain reads use of a page.

use zettel_api::{Block, PageBody};
use zettel_collab::Position;
use zettel_doc::blocks::SearchText;

use super::{BodyRef, Writer};
use crate::stub::not_built;
use crate::{Db, DbError};

/// Which code made a projection. Raise it whenever the same document would give other blocks or another
/// text, and the server makes all of them again.
pub const PROJECTOR_VERSION: i16 = 1;

/// The content of a page, in the two forms that are stored. Making it takes a while for a large page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContent {
    blocks: Vec<Block>,
    text: SearchText,
}

impl PageContent {
    #[must_use]
    pub fn new(blocks: Vec<Block>) -> Self {
        Self {
            text: SearchText::of(&blocks),
            blocks,
        }
    }

    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    #[must_use]
    pub fn text(&self) -> &SearchText {
        &self.text
    }
}

/// The content of a page at one stored entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    pub at: Position,
    pub content: PageContent,
}

impl Db {
    /// Stores the content of a page and its links to other pages. `false`: a newer one is there.
    ///
    /// If the blocks differ from those stored, `pages.updated_at` becomes the time of the last edit in them,
    /// and never goes back. If the text differs, the page gets a new `search_version` as well: the trigger
    /// would miss an edit from before the page was renamed. Every projection that changed something is
    /// announced as [`BodyProjected`](crate::WorkspaceSignal::BodyProjected), and as
    /// [`Pages`](crate::WorkspaceSignal::Pages) at most once a minute for a page.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn store_projection(
        &self,
        _writer: &Writer,
        _body: &BodyRef,
        _projection: &Projection,
    ) -> Result<bool, DbError> {
        not_built()
    }

    /// The content of a page, if the projection is of the last entry that is stored and by this version.
    /// Otherwise the body itself has to be read. A page that was never opened is empty.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn projected_body(&self, _body: &BodyRef) -> Result<Option<PageBody>, DbError> {
        not_built()
    }
}
