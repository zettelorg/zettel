//! What is said about the comments of a page, and about what somebody was told of them.

use super::deed::{CommentDeed, Deed, InboxDeed, Readers};
use super::measure::{is_public, people_on, place_of};
use crate::DbError;
use crate::comments::TO_READ_COMMENTS;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

impl WorkspaceTx {
    /// Something is done to the comments of `page`. For what goes, before it is gone.
    pub(crate) async fn tell_comments(
        &mut self,
        page: &LivePage,
        what: CommentDeed,
    ) -> Result<(), DbError> {
        page.belongs_to(self)?;
        if !self.needs_approval() {
            return Ok(());
        }
        let mut people = people_on(self, page.list().effective()).await?;
        people.retain(|_, person| person.level >= TO_READ_COMMENTS);
        let readers = Readers {
            is_public: is_public(self, page.page_id()).await?,
            ..Readers::of(&people)
        };
        let on = place_of(self, (page.space_id(), Some(page.page_id()))).await?;
        self.tell(Deed::Comments { on, what, readers });
        Ok(())
    }

    /// The caller marks what they were told as read, or as unread.
    pub(crate) fn tell_inbox(&mut self, what: InboxDeed) {
        self.tell(Deed::Inbox(what));
    }
}
