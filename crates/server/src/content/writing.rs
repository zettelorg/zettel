//! Changing the text of a page for a program, while people type on it.
//!
//! Everything goes through the page's room, which makes the change in its own document like something that
//! somebody typed: so it is saved in order with what others write, they see it when it is stored, and what
//! they type meanwhile stays. A change is planned for one version of the page, and the room refuses it if
//! the page has another one by then, also one that is not saved yet. A version is one of a single page: see
//! [`PageVersion`]. So whoever names the version that they have read changes nothing else. Whoever names none
//! changes what is there, and what they replace is kept.
//!
//! The steps of a change, each of which can refuse it, and none that a later one could regret:
//!
//! 1. who asks may edit the page, and its room is opened;
//! 2. the page is read, and the change made of it. What no version of the page could take is refused here;
//! 3. they still may;
//! 4. the version before it is kept, unless something is only added, and is taken back if step 5 refuses for whatever
//!    reason. It stays if the change may have been stored, and if the request or the server ends just here;
//!    Whoever has lost against somebody who types has the room for themselves then, before the page is read again;
//! 5. the room takes the change, if the page is still what was read, and stores it. That it was made, by which name and
//!    for which program, is stored in the same transaction. So it does not matter whether anybody still waits.

use std::sync::Arc;

use tokio::sync::oneshot;
use zettel_api::{
    Block, BlockContent, BodyPoint, HeadingWords, PageId, PageVersion, VersionCause, VersionId,
};
use zettel_collab::{EditRefused, Plan, Planned, Receipt, check_blocks};
use zettel_db::body::{Kept, NewRevision, PageContent};
use zettel_db::{DbError, PageAccess, Scope};
use zettel_doc::blocks::{KnownThreads, check_new_among, held, weigh};
use zettel_doc::markdown::Names;

use super::memory::{
    Claim, Size, Work, check_page, claim, most_of_page, replacing, turn_of, whose,
};
use super::names::NameBook;
use super::refused::{
    BODY_CHANGED, HeadingFor, Reached, cannot_write, no_heading, refused, unwritable,
};
use super::stored::{self, Content};
use crate::app_error::AppError;
use crate::collab::{AlonePage, BodyStore, OpenPage, VersionTurn};
use crate::{AppState, Lane};

/// How often a change of whatever is there is made again because somebody was typing.
const TRIES: usize = 8;

/// So many of them are made while others go on. Who types without a pause is faster than a change of a large page each
/// time, so after that they wait for it.
const IN_PASSING: usize = 2;

/// Which version of a page may be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Expected {
    Version(BodyPoint),
    /// The one that is there, whatever it is.
    Any,
}

impl Expected {
    /// The version that somebody has read, if they say one.
    pub(super) fn of(read: Option<BodyPoint>) -> Self {
        read.map_or(Self::Any, Self::Version)
    }

    /// A plan that is made for no other version.
    fn of_plan(self, plan: Plan) -> Plan {
        match self {
            Self::Version(read) => plan.only_on(read),
            Self::Any => plan,
        }
    }
}

/// What the pages and people are called that the headings of a page name, for one reader, at one version of the page.
#[derive(Debug)]
struct Headings {
    at: BodyPoint,
    names: Names,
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

    /// The memory that this and what is made of it take, beside the page as it is.
    fn takes(&self) -> usize;

    /// The same once the page is there to look at, for a change that can become more on one page than on another. If it
    /// says more than was claimed, the page is read again with a claim for that.
    fn takes_on(
        &self,
        _current: &Arc<Content>,
        _claim: &Claim,
    ) -> impl Future<Output = Result<usize, AppError>> + Send {
        std::future::ready(Ok(self.takes()))
    }

    /// Makes it of what is on the page, and with the marks of no other threads than `known`, which the page has at
    /// this try. It is asked again if the page has changed, and any version will do. `claim` goes along with work on
    /// the processor.
    fn make(
        &self,
        current: &Arc<Content>,
        known: &KnownThreads,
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

/// A page that somebody has for themselves, to make something else of it. Everybody goes on when it is dropped.
#[derive(Debug)]
struct Quiet {
    alone: AlonePage,
    turn: VersionTurn,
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

    /// The comment threads that the page has now. Whatever is written to it may have their marks, on the words
    /// that have them or on others, and the mark of no other thread: see [`KnownThreads`].
    pub(super) async fn threads(&self) -> Result<KnownThreads, AppError> {
        Ok(self.state.db().threads_on(&self.page).await?)
    }

    /// How a point of this page is called outside.
    pub(super) fn version(&self, at: BodyPoint) -> PageVersion {
        PageVersion::of(self.id(), at)
    }

    /// Adds blocks at the end of the page, or of what stands `under` a heading. The answer is the version with them,
    /// which may have more in it that nobody has told the author.
    pub(super) async fn add(
        &self,
        blocks: Vec<Block>,
        under: Option<HeadingWords>,
        expected: Expected,
    ) -> Result<BodyPoint, AppError> {
        match under {
            Some(heading) => {
                let read = self.headings().await?;
                self.add_under(heading, blocks, read, expected).await
            }
            None => {
                let (bytes, _claim) = self.check_added(&blocks).await?;
                let plan = |tell: Tell| expected.of_plan(Plan::append(blocks, tell));
                let added = self.spending(bytes, self.edit(plan)).await?;
                added.ok_or(BODY_CHANGED.into())
            }
        }
    }

    /// Adds blocks under a heading, which is found by what the author reads there: also by the names of pages and people
    /// that it links to, which were `read` before the room is asked. If the page has no such heading, somebody may have put
    /// a link into one just then. So they are read once more, for as long as the page has another version each time.
    async fn add_under(
        &self,
        heading: HeadingWords,
        blocks: Vec<Block>,
        mut read: Headings,
        expected: Expected,
    ) -> Result<BodyPoint, AppError> {
        for _ in 0..TRIES {
            let (bytes, claim) = self.check_added(&blocks).await?;
            let (say, mut nowhere) = oneshot::channel();
            let edited = self.edit(|tell: Tell| {
                let (heading, blocks) = (heading.clone().into(), blocks.clone());
                let tell = move |planned: Planned| {
                    if matches!(planned, Planned::NoSection(_)) {
                        // Whoever asked may have stopped waiting.
                        let _ = say.send(());
                    }
                    tell(planned);
                };
                expected.of_plan(Plan::append_under(heading, read.names, blocks, tell))
            });
            let added = self.spending(bytes, edited).await;
            // Nobody waits for a claim with another one in hand.
            drop(claim);
            let now = match nowhere.try_recv() {
                Ok(()) => Some(self.headings().await?),
                Err(_) => None,
            };
            match now.filter(|now| now.at != read.at) {
                Some(now) => read = now,
                None => return added?.ok_or(BODY_CHANGED.into()),
            }
        }
        Err(AppError::PageBusy)
    }

    /// The last look before blocks are added: how much is stored for them, and the memory that they take.
    async fn check_added(&self, blocks: &[Block]) -> Result<(usize, Claim), AppError> {
        // What is there already, the room adds to it.
        check_page(most_of_page(self.state), blocks, 0)?;
        let takes = Work::Blocks.takes(Size::of_blocks(blocks));
        let claim = claim(self.state, whose(self.scope()), takes).await?;
        self.may_still_write().await?;
        Ok((held(blocks), claim))
    }

    /// It is a read of its own, before the memory for a change is claimed.
    async fn headings(&self) -> Result<Headings, AppError> {
        let read = stored::read_to_change(self.state, &self.page, 0);
        let (Content { at, mut blocks }, _claim) = read.await?;
        blocks.retain(|block| matches!(block.content, BlockContent::Heading { .. }));
        let mut book = NameBook::new(self.state.db(), self.scope());
        book.learn(&blocks).await?;
        let names = book.names().clone();
        Ok(Headings { at, names })
    }

    /// Makes something else of the page.
    pub(super) async fn replace<C: Change>(
        &self,
        expected: Expected,
        change: &C,
    ) -> Result<Replaced<C::Note>, AppError> {
        let mut claimed = change.takes();
        let mut tries = 0;
        let mut have: Option<Claim> = None;
        while tries < TRIES {
            // Before it is read, and with the memory of the last try: the others wait for no more than has to be.
            let quiet = match (tries < IN_PASSING, expected) {
                (true, _) | (false, Expected::Version(_)) => None,
                (false, Expected::Any) => {
                    let quiet = self.quiet().await?;
                    if quiet.is_none() {
                        tries += 1;
                        continue;
                    }
                    quiet
                }
            };
            let read = stored::read_once_more(self.state, &self.page, (have.take(), claimed));
            let (current, claim) = read.await?;
            let current = Arc::new(current);
            if expected != Expected::Any && expected != Expected::Version(current.at) {
                return Err(BODY_CHANGED.into());
            }
            let takes = change.takes_on(&current, &claim).await?;
            if takes > claimed {
                // No try yet: nobody was faster. It is always more than the time before, so this comes to an end. What was
                // read goes away first, because nobody waits for a claim with another one in hand.
                claimed = takes;
                continue;
            }
            tries += 1;
            // Read once for each try, after the page: what is made of the page and what the room is held to know the
            // same threads. A thread that goes after this takes its mark off the page, which is not `current` then, and
            // if it had none, a mark that comes back with the text is the mark of nothing.
            let known = self.threads().await?;
            let (wanted, note) = change.make(&current, &known, &claim).await?;
            have = Some(claim.clone());
            let wanted = (wanted, known);
            let put = self.put(C::KEPT, (current, claim), wanted, quiet);
            match (put.await?, expected) {
                (Some((at, kept)), _) => return Ok(Replaced { at, kept, note }),
                (None, Expected::Version(_)) => return Err(BODY_CHANGED.into()),
                (None, Expected::Any) => {}
            }
        }
        // It takes longer than others can be made to wait.
        Err(AppError::PageBusy)
    }

    /// The page for this change alone. In this order: whoever has their turn waits for the room, and nobody the other way
    /// around. `None`: it was over before everything that came first was stored.
    async fn quiet(&self) -> Result<Option<Quiet>, AppError> {
        let turn = replacing(self.state, self.page.body()).await?;
        match self.room.alone().await {
            Ok(alone) => Ok(Some(Quiet { alone, turn })),
            Err(EditRefused::Changed) => Ok(None),
            Err(why) => Err(refused(why, Reached::Nothing)),
        }
    }

    /// `None`: the page is not `current` any more, and nothing was changed. `why`: of the version that is kept.
    async fn put(
        &self,
        why: VersionCause,
        (current, claim): (Arc<Content>, Claim),
        (wanted, known): (Wanted, KnownThreads),
        quiet: Option<Quiet>,
    ) -> Result<Option<(BodyPoint, Option<VersionId>)>, AppError> {
        let have = Arc::clone(&current);
        let held_there = claim.clone();
        let most = most_of_page(self.state);
        let checked = self.state.cpu().run(Lane::Interactive, move || {
            let _claim = held_there;
            check_page(most, &wanted.blocks, weigh(&have.blocks))?;
            check_replacement(&have.blocks, &wanted.blocks, &known)?;
            Ok::<_, AppError>((wanted, known))
        });
        let (Wanted { blocks, new_bytes }, known) = checked.await??;
        self.may_still_write().await?;
        let at = current.at;
        let is_changed = current.blocks != blocks;
        let to_keep = if is_changed { held(&current.blocks) } else { 0 };
        let replaced = async {
            // Nobody else who replaces something finds the version of this try and rests on it, in case it is taken back.
            let (turn, alone) = match quiet {
                Some(Quiet { alone, turn }) => (turn, Some(alone)),
                None => (replacing(self.state, self.page.body()).await?, None),
            };
            let kept = match is_changed {
                true => self.keep(&turn, current, why).await?,
                false => None,
            };
            let edited = self.edit_with(alone.as_ref(), |tell| match why {
                VersionCause::BeforeRestore => Plan::bring_back(at, blocks, known, tell),
                VersionCause::Auto | VersionCause::BeforeReplace | VersionCause::BeforeRestart => {
                    Plan::replace(at, blocks, known, tell)
                }
            });
            let edited = edited.await;
            drop(claim);
            // Or there would be one for every try, and the history would tell of a change that never was.
            if let Some(kept) = kept.filter(|_| has_changed_nothing(&edited)) {
                self.take_back(&turn, kept).await;
            }
            let version = kept.map(|kept| kept.version);
            Ok(edited?.map(|at| (at, version)))
        };
        self.spending(new_bytes + to_keep, replaced).await
    }

    /// Everything that is stored counts, the version that is kept as well. A change that was not made costs nothing, or
    /// whoever tries it again while others type could write nothing at all after a while.
    async fn spending<T>(
        &self,
        bytes: usize,
        change: impl Future<Output = Result<Option<T>, AppError>>,
    ) -> Result<Option<T>, AppError> {
        let spent = self.room.spend(bytes);
        spent.map_err(|wait| AppError::RateLimited { wait })?;
        let changed = change.await;
        if has_changed_nothing(&changed) {
            self.room.give_back(bytes);
        }
        changed
    }

    /// The last look at what the caller may do. After this there is nothing to wait for but the version that is
    /// kept, and the save.
    async fn may_still_write(&self) -> Result<(), AppError> {
        Ok(self.state.db().may_still_write(&self.page).await?)
    }

    /// There is a way back from everything that was replaced.
    async fn keep(
        &self,
        turn: &VersionTurn,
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
        Ok(self.store.capture_revision(turn, made.await?).await?)
    }

    /// The version stays if that fails: it only has a text that was on the page. What became of the change is the answer
    /// all the same.
    async fn take_back(&self, turn: &VersionTurn, kept: Kept) {
        let forgotten = self.store.forget_revision(turn, kept).await;
        if let Err(error) = forgotten {
            let page = self.id().0;
            tracing::warn!(error = ?anyhow::Error::from(error), ?page, "a version stays that was kept for nothing");
        }
    }

    /// Gives a plan to the room. `None`: the page is another version than the one that it was made for.
    async fn edit(&self, plan: impl FnOnce(Tell) -> Plan) -> Result<Option<BodyPoint>, AppError> {
        self.edit_with(None, plan).await
    }

    /// The same for somebody who may have the room for themselves.
    async fn edit_with(
        &self,
        alone: Option<&AlonePage>,
        plan: impl FnOnce(Tell) -> Plan,
    ) -> Result<Option<BodyPoint>, AppError> {
        let (tell, told) = oneshot::channel();
        let plan = plan(Box::new(move |planned| {
            // Whoever asked may have stopped waiting.
            let _ = tell.send(planned);
        }));
        let plan = plan.with(Arc::clone(&self.receipt));
        let edited = match alone {
            None => self.room.edit(plan).await,
            Some(alone) => self.room.edit_alone(plan, alone).await,
        };
        let refusal = match edited {
            Ok(at) => return Ok(Some(at)),
            Err(refusal) => refusal,
        };
        match (told.await, refusal) {
            (Ok(Planned::Unwritable(error)), _) => Err(unwritable(&error)),
            (Ok(Planned::NoSection(error)), _) => Err(no_heading(&error, HeadingFor::Writing)),
            (_, EditRefused::Changed) => Ok(None),
            (Ok(Planned::Made), refusal) => Err(refused(refusal, Reached::Save)),
            // Nobody will say anything any more: the plan was never made.
            (Err(_), refusal) => Err(refused(refusal, Reached::Nothing)),
        }
    }
}

/// Whether it is certain that the page is as it was. If it is not, a version from before the change has to stay: it may
/// be the way back.
fn has_changed_nothing<T>(changed: &Result<Option<T>, AppError>) -> bool {
    match changed {
        Ok(at) => at.is_none(),
        Err(AppError::Database(DbError::OutcomeUnknown(_))) => false,
        Err(_) => true,
    }
}

/// What the room would refuse in any case, before a version is kept for it.
pub(super) fn check_replacement(
    have: &[Block],
    wanted: &[Block],
    known: &KnownThreads,
) -> Result<(), AppError> {
    let fits = check_blocks(have.len(), wanted.len());
    fits.map_err(|why| refused(why, Reached::Nothing))?;
    check_new_among(have, wanted, known).map_err(|error| unwritable(&error))
}

/// Hears what became of a plan.
type Tell = Box<dyn FnOnce(Planned) + Send>;

#[cfg(test)]
#[path = "writing_tests.rs"]
mod tests;
