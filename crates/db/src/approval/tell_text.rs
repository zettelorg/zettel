//! What is said about the text of a page, before it is changed.

use super::deed::{Deed, Readers};
use super::measure::{people_on, place_of};
use crate::DbError;
use crate::body::TextChange;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

impl WorkspaceTx {
    /// The text of `page` is about to be changed. That is done by somebody else, once this transaction has
    /// ended, so it is not written down as done.
    pub(crate) async fn tell_text(
        &mut self,
        page: &LivePage,
        change: TextChange,
    ) -> Result<(), DbError> {
        page.belongs_to(self)?;
        self.only_asks();
        if !self.needs_approval() {
            return Ok(());
        }
        let people = people_on(self, page.list().effective()).await?;
        let readers = Readers::of(&people);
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
