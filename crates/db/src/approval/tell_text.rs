//! What is said about the text of a page, before it is changed.

use super::deed::{Deed, Readers};
use super::measure::{is_public, people_on, place_of};
use crate::DbError;
use crate::body::TextChange;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

impl WorkspaceTx {
    /// The text of `page` is changed: by this transaction, or once it has ended and only asked.
    pub(crate) async fn tell_text(
        &mut self,
        page: &LivePage,
        change: TextChange,
    ) -> Result<(), DbError> {
        page.belongs_to(self)?;
        if !self.needs_approval() {
            return Ok(());
        }
        let people = people_on(self, page.list().effective()).await?;
        let readers = Readers {
            is_public: is_public(self, page.page_id()).await?,
            ..Readers::of(&people)
        };
        let page = place_of(self, (page.space_id(), Some(page.page_id()))).await?;
        self.tell(match change {
            TextChange::Append => Deed::Write { to: page, readers },
            TextChange::Rewrite(extent) => Deed::Rewrite {
                page,
                extent,
                readers,
            },
            TextChange::BeginAgain(with) => Deed::Recover {
                page,
                with,
                readers,
            },
        });
        Ok(())
    }
}
