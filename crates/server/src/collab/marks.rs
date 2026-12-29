//! The mark that a deleted comment thread has left on the words of its page.
//!
//! The thread went in one transaction, which wrote down that its mark is still to go
//! ([`MarkLeft`]). Here the page's room takes the mark off, and only when that is stored is it no longer
//! written down. So whatever comes in between, a server that stops or a page that takes no change at that
//! moment, the mark is taken off later: [`left_behind`] finds everything that waits.

use std::sync::Arc;

use zettel_collab::{EditRefused, Plan};
use zettel_db::DbError;
use zettel_db::comments::{LeftInText, MarkLeft};

use super::{Collab, Rooms};

/// Each question takes the same.
const AT_ONCE: u32 = 200;

/// Why a mark is still there.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StillThere {
    #[error("the page takes no change at the moment")]
    Page(#[from] EditRefused),
    #[error(transparent)]
    Database(#[from] DbError),
}

impl Collab {
    /// Takes the mark that a deleted thread has left off the words of its page, and waits until that is
    /// stored. If it cannot be done now, it is done later, and soon: the rooms look for what is left.
    pub(crate) async fn take_off(&self, left: LeftInText) {
        let (Some(rooms), LeftInText::Mark(left)) = (&self.rooms, left) else {
            return;
        };
        if let Err(error) = take_off(rooms, left).await {
            later(&left, error);
            rooms.left_behind.notify_one();
        }
    }

    /// A delete that ended with this may have gone through all the same, with a mark written down that
    /// nobody here was given to take off: the rooms look soon for what is left.
    pub(crate) fn may_have_left(&self, error: &DbError) {
        if let (Some(rooms), DbError::OutcomeUnknown(_)) = (&self.rooms, error) {
            rooms.left_behind.notify_one();
        }
    }

    /// Takes away the comment threads that are not there and that nobody is making, and the marks that
    /// deleted threads have left, as the rooms do by themselves every hour. Returns how many threads went.
    ///
    /// # Errors
    ///
    /// Fails if the database does. What is left is found the next time.
    pub async fn tidy_comments(&self) -> anyhow::Result<u64> {
        let Some(rooms) = &self.rooms else {
            return Ok(0);
        };
        left_behind(rooms).await?;
        rooms.store.tidy_placings().await
    }
}

fn later(left: &MarkLeft, error: StillThere) {
    let page = left.body().page_id().0;
    let error = anyhow::Error::from(error);
    tracing::warn!(
        ?error,
        ?page,
        "the mark of a deleted comment thread is taken off the text later"
    );
}

/// The room of the page takes the mark off, in the name of whoever deleted the thread. A text that does not
/// have it stays as it is.
async fn take_off(rooms: &Arc<Rooms>, left: MarkLeft) -> Result<(), StillThere> {
    let room = rooms.open_page(left.body(), left.deleted_by()).await?;
    room.edit(Plan::unmark(left.thread())).await?;
    rooms.store.mark_taken_off(left).await?;
    Ok(())
}

/// Takes off every mark that waits for it, on pages that are not in the trash. One that cannot be taken off
/// now stays written down.
pub(super) async fn left_behind(rooms: &Arc<Rooms>) -> Result<(), DbError> {
    let mut after = None;
    loop {
        let marks = rooms.store.marks_left(after, AT_ONCE).await?;
        let Some(last) = marks.last() else {
            return Ok(());
        };
        after = Some(*last);
        for left in marks {
            if let Err(error) = take_off(rooms, left).await {
                later(&left, error);
            }
        }
    }
}
