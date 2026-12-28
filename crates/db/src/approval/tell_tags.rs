//! What is said about tags. A visitor with a public link sees none, so it makes no difference here who has one.

use zettel_api::{PageId, SpaceId, TagEdit, TagId, TagName};

use super::deed::{Deed, Label, Named, Place, Readers};
use super::measure::{label_of_tag, pages_with, people_on, place_of, spot_of, who_sees};
use crate::DbError;
use crate::write::WorkspaceTx;

impl WorkspaceTx {
    pub(crate) async fn tell_new_tag(&mut self) -> Result<(), DbError> {
        self.tell_name(Named::NewTag).await
    }

    /// Before it gets another name or colour.
    pub(crate) async fn tell_tag_edit(
        &mut self,
        tag: TagId,
        edit: &TagEdit,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let (name, seen_by) = (label_of_tag(self, tag).await?, who_sees(self, tag).await?);
            self.tell(match edit {
                TagEdit::Rename { .. } => Deed::RenameTag { tag: name, seen_by },
                TagEdit::SetColor { .. } => Deed::ColorTag { tag: name, seen_by },
            });
        }
        Ok(())
    }

    /// Before it is deleted.
    pub(crate) async fn tell_tag_gone(&mut self, tag: TagId) -> Result<(), DbError> {
        if self.needs_approval() {
            let pages = pages_with(self, tag).await?;
            let tag = label_of_tag(self, tag).await?;
            self.tell(Deed::DeleteTag { tag, pages });
        }
        Ok(())
    }

    pub(crate) async fn tell_tagging(
        &mut self,
        tag: TagId,
        space: SpaceId,
        page: PageId,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let (tag, to, readers) = self.tag_and_page(tag, space, page).await?;
            self.tell(Deed::TagPage { tag, to, readers });
        }
        Ok(())
    }

    /// Before it is taken off.
    pub(crate) async fn tell_untagging(
        &mut self,
        tag: TagId,
        space: SpaceId,
        page: PageId,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let (tag, from, readers) = self.tag_and_page(tag, space, page).await?;
            self.tell(Deed::UntagPage { tag, from, readers });
        }
        Ok(())
    }

    async fn tag_and_page(
        &mut self,
        tag: TagId,
        space: SpaceId,
        page: PageId,
    ) -> Result<(Label<TagName>, Place, Readers), DbError> {
        let tag = label_of_tag(self, tag).await?;
        let list = spot_of(self, page).await?.list();
        let readers = Readers::of(&people_on(self, list).await?);
        Ok((tag, place_of(self, (space, Some(page))).await?, readers))
    }
}
