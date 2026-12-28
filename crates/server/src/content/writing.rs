//! Changing the text of a page for a program, while people type on it.
//!
//! Everything goes through the page's room, which makes the change in its own document like something that
//! somebody typed: so it is saved in order with what others write, they see it when it is stored, and what
//! they type meanwhile stays. A change is planned for one version of the page, and the room refuses it if
//! the page has another one by then, also one that is not saved yet. A version is one of a single page: see
//! [`PageVersion`]. So whoever names the version that they have read replaces nothing else. Whoever names none
//! replaces what is there, and that is kept.
//!
//! The steps of a change, each of which can refuse it, and none that a later one could regret:
//!
//! 1. who asks may edit the page, and its room is opened;
//! 2. the page is read, and the change made of it;
//! 3. they still may, and whoever has to approve what a program does agrees to this very change;
//! 4. the version before it is kept, unless something is only added, and is taken back if step 5 refuses because somebody
//!    has typed;
//! 5. the room takes the change, if the page is still what was read, and stores it. That it was made, by which name and
//!    for which program, is stored in the same transaction. So it does not matter whether anybody still waits.

use std::sync::Arc;

use tokio::sync::oneshot;
use zettel_api::{Block, BodyPoint, PageId, PageVersion, VersionCause, VersionId};
use zettel_collab::{EditRefused, Plan, Planned, Receipt};
use zettel_db::body::{Kept, NewRevision, PageContent, TextChange};
use zettel_db::{PageAccess, Scope};
use zettel_doc::blocks::{Extent, held, weigh};

use super::memory::{
    Claim, Size, Work, check_page, claim, most_of_page, replacing, turn_of, whose,
};
use super::refused::{BODY_CHANGED, Reached, cannot_write, refused, unwritable};
use super::stored::{self, Content};
use crate::app_error::AppError;
use crate::collab::{BodyStore, OpenPage};
use crate::{AppState, Lane};

/// How often a change of whatever is there is made again because somebody was typing.
const TRIES: usize = 8;

/// Which version of a page may be replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Expected {
    Version(BodyPoint),
    /// The one that is there, whatever it is.
    Any,
}

/// What a page is to have.
#[derive(Debug)]
pub(super) struct Wanted {
    pub(super) blocks: Vec<Block>,
    /// About how many bytes of it are new.
    pub(super) new_bytes: usize,
}

/// How a page becomes another one.
pub(super) trait Change: Sync {
    /// What there is to say about it afterwards.
    type Note: Send;

    /// Why the version before it is kept.
    const KEPT: VersionCause = VersionCause::BeforeReplace;

    /// What it is for whoever has to approve it.
    fn told(&self, extent: Extent) -> TextChange {
        TextChange::Rewrite(extent)
    }

    /// The memory that this and what is made of it take, beside the page as it is.
    fn takes(&self) -> usize;

    /// Makes it of what is on the page. It is asked again if that has changed, and any version will do. `claim`
    /// goes along with work on the processor.
    fn make(
        &self,
        current: &Arc<Content>,
        claim: &Claim,
    ) -> impl Future<Output = Result<(Wanted, Self::Note), AppError>> + Send;
}

/// A page that was made something else.
#[derive(Debug)]
pub(super) struct Replaced<Note> {
    pub(super) at: BodyPoint,
    /// The version with what was there. `None`: that was the same.
    pub(super) kept: Option<VersionId>,
    pub(super) note: Note,
}

/// A page that is open for a change, for somebody who may make it.
#[derive(Debug)]
pub(super) struct Writing<'a> {
    state: &'a AppState,
    page: PageAccess,
    room: OpenPage,
    store: &'a Arc<dyn BodyStore>,
    receipt: Arc<Receipt>,
}

impl<'a> Writing<'a> {
    pub(super) async fn begin(
        state: &'a AppState,
        scope: &Scope,
        page: PageId,
    ) -> Result<Self, AppError> {
        Self::begin_with(state, scope, page, scope.receipt()).await
    }

    /// The same for a change that has more to be written down with it.
    pub(super) async fn begin_with(
        state: &'a AppState,
        scope: &Scope,
        page: PageId,
        mut receipt: Receipt,
    ) -> Result<Self, AppError> {
        let page = state.db().text_to_change(scope, page).await?;
        let store = state.collab().store().ok_or_else(cannot_write)?;
        if let Some(name) = receipt.name {
            receipt.turn = Some(Box::new(turn_of(state, name).await?));
        }
        let room = state.collab().open(page.body(), scope.user_id()).await;
        let room = room.map_err(|why| refused(why, Reached::Nothing))?;
        // Not before the page is open: that waits for a save which an earlier room, or server, has begun.
        state.db().is_new_edit(scope).await?;
        Ok(Self {
            state,
            page,
            room,
            store,
            receipt: Arc::new(receipt),
        })
    }

    pub(super) fn scope(&self) -> &Scope {
        self.page.scope()
    }

    pub(super) fn id(&self) -> PageId {
        self.page.page_id()
    }

    /// How a point of this page is called outside.
    pub(super) fn version(&self, at: BodyPoint) -> PageVersion {
        PageVersion::of(self.id(), at)
    }

    /// Adds blocks at the end. The answer is the version with them, which may have more in it that nobody has
    /// told the author.
    pub(super) async fn append(&self, blocks: Vec<Block>) -> Result<BodyPoint, AppError> {
        // What is there already, the room adds to it.
        check_page(most_of_page(self.state), &blocks, 0)?;
        let takes = Work::Blocks.takes(Size::of_blocks(&blocks));
        let _claim = claim(self.state, whose(self.scope()), takes).await?;
        self.agree(TextChange::Append).await?;
        self.spend(held(&blocks))?;
        let edited = self.edit(|tell| Plan::append(blocks, tell));
        // This plan fits every version.
        edited.await?.ok_or(BODY_CHANGED.into())
    }

    /// Makes something else of the page.
    pub(super) async fn replace<C: Change>(
        &self,
        expected: Expected,
        change: &C,
    ) -> Result<Replaced<C::Note>, AppError> {
        for _ in 0..TRIES {
            let read = stored::read_to_change(self.state, &self.page, change.takes());
            let (current, claim) = read.await?;
            let current = Arc::new(current);
            if expected != Expected::Any && expected != Expected::Version(current.at) {
                return Err(BODY_CHANGED.into());
            }
            let (wanted, note) = change.make(&current, &claim).await?;
            match (self.put(change, current, wanted, claim).await?, expected) {
                (Some((at, kept)), _) => return Ok(Replaced { at, kept, note }),
                (None, Expected::Version(_)) => return Err(BODY_CHANGED.into()),
                (None, Expected::Any) => {}
            }
        }
        // Somebody types without a pause.
        Err(AppError::PageBusy)
    }

    /// `None`: the page is not `current` any more, and nothing was changed.
    async fn put<C: Change>(
        &self,
        change: &C,
        current: Arc<Content>,
        wanted: Wanted,
        claim: Claim,
    ) -> Result<Option<(BodyPoint, Option<VersionId>)>, AppError> {
        let have = Arc::clone(&current);
        let held_there = claim.clone();
        let most = most_of_page(self.state);
        let measured = self.state.cpu().run(Lane::Interactive, move || {
            let _claim = held_there;
            check_page(most, &wanted.blocks, weigh(&have.blocks))?;
            let extent = Extent::between(&have.blocks, &wanted.blocks);
            Ok::<_, AppError>((extent, wanted))
        });
        let (extent, Wanted { blocks, new_bytes }) = measured.await??;
        self.agree(change.told(extent)).await?;
        let at = current.at;
        let is_changed = current.blocks != blocks;
        let to_keep = if is_changed { held(&current.blocks) } else { 0 };
        self.spend(new_bytes + to_keep)?;
        // Nobody else who replaces something finds the version of this try and rests on it, in case it is taken back.
        let _turn = replacing(self.state, self.id()).await?;
        let kept = match is_changed {
            true => self.keep(current, C::KEPT).await?,
            false => None,
        };
        let edited = self.edit(|tell| Plan::replace(at, blocks, tell)).await;
        drop(claim);
        match (edited?, kept) {
            (Some(at), kept) => Ok(Some((at, kept.map(|kept| kept.version)))),
            // Or there would be one for every try.
            (None, Some(kept)) => {
                self.store.forget_revision(self.page.body(), kept).await?;
                Ok(None)
            }
            (None, None) => Ok(None),
        }
    }

    /// Everything that is stored counts, the version that is kept as well.
    fn spend(&self, bytes: usize) -> Result<(), AppError> {
        let spent = self.room.spend(bytes);
        spent.map_err(|wait| AppError::RateLimited { wait })
    }

    /// The last look at what the caller may do. After this there is nothing to wait for but the version that is
    /// kept, and the save.
    async fn agree(&self, change: TextChange) -> Result<(), AppError> {
        Ok(self.state.db().agree_to_text(&self.page, change).await?)
    }

    /// There is a way back from everything that was replaced.
    async fn keep(
        &self,
        current: Arc<Content>,
        cause: VersionCause,
    ) -> Result<Option<Kept>, AppError> {
        let made = self
            .state
            .cpu()
            .run(Lane::Interactive, move || NewRevision {
                at: current.at.into(),
                cause,
                content: PageContent::new(current.blocks.clone()),
            });
        let body = self.page.body();
        Ok(self.store.capture_revision(body, made.await?).await?)
    }

    /// Gives a plan to the room. `None`: the page is another version than the one that it was made for.
    async fn edit(&self, plan: impl FnOnce(Tell) -> Plan) -> Result<Option<BodyPoint>, AppError> {
        let (tell, told) = oneshot::channel();
        let plan = plan(Box::new(move |planned| {
            // Whoever asked may have stopped waiting.
            let _ = tell.send(planned);
        }));
        let plan = plan.with(Arc::clone(&self.receipt));
        let refusal = match self.room.edit(plan).await {
            Ok(at) => return Ok(Some(at)),
            Err(refusal) => refusal,
        };
        match (told.await, refusal) {
            (Ok(Planned::Unwritable(error)), _) => Err(unwritable(&error)),
            (_, EditRefused::Changed) => Ok(None),
            (Ok(Planned::Made), refusal) => Err(refused(refusal, Reached::Save)),
            // Nobody will say anything any more: the plan was never made.
            (Err(_), refusal) => Err(refused(refusal, Reached::Nothing)),
        }
    }
}

/// Hears what became of a plan.
type Tell = Box<dyn FnOnce(Planned) + Send>;

#[cfg(test)]
#[path = "writing_tests.rs"]
mod tests;
