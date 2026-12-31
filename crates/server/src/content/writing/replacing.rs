//! Making something else of a page: the tries in passing, and the ones while everybody else waits.
//!
//! **Nobody waits for memory with the page or its turn in hand**: whoever holds that memory may be waiting for them. So a try
//! has all of its memory first ([`Stock`]), the page is given only for that ([`Writing::quiet`]), and what is read then is
//! read with it and no more ([`stored::read_with`]). If it turns out to be too little, all of it is given back, and the next
//! try asks for more.

use std::sync::Arc;

use zettel_api::{Block, BodyPoint, VersionCause, VersionId};
use zettel_collab::{EditRefused, Plan};
use zettel_db::body::{Kept, NewRevision, PageContent};
use zettel_doc::blocks::{KnownThreads, held, weigh};

use super::super::memory::{Claim, Size, Work, check_page, claim, most_of_page, replacing, whose};
use super::super::refused::{BODY_CHANGED, Reached, refused};
use super::super::share::Enough;
use super::super::stored::{self, Content};
use super::{
    Change, Expected, Replaced, TRIES, Wanted, Writing, check_replacement, has_changed_nothing,
};
use crate::Lane;
use crate::app_error::AppError;
use crate::collab::{AlonePage, ChangeMemory, TimeAlone, VersionTurn, Way};

/// So many of them are made while others go on. Who types without a pause is faster than a change of a large page each
/// time, so after that they wait for it.
pub(super) const IN_PASSING: usize = 2;

/// So much a page may grow while somebody waits to have it alone, besides a quarter of what it is.
const SPARE: usize = 256 << 10;

/// How much memory one try takes, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Needs {
    /// To read the page.
    page: usize,
    /// For what the change makes of it.
    more: usize,
    /// For the change on its way to the room.
    change: usize,
}

impl Needs {
    /// For a page that has these blocks now, and is to have `wanted`.
    fn of(current: &[Block], more: usize, wanted: &Wanted) -> Self {
        Self {
            page: Work::Document.takes(Size::of_blocks(current)),
            more,
            change: held(&wanted.blocks),
        }
    }

    /// Enough for both.
    fn and(self, other: Self) -> Self {
        Self {
            page: self.page.max(other.page),
            more: self.more.max(other.more),
            change: self.change.max(other.change),
        }
    }

    fn with_some_to_spare(self) -> Self {
        let spare = |bytes: usize| bytes.saturating_add(bytes / 4).saturating_add(SPARE);
        Self {
            page: spare(self.page),
            more: self.more,
            change: spare(self.change),
        }
    }
}

/// All the memory of one try, before anybody waits for it.
#[derive(Debug)]
struct Stock {
    claim: Claim,
    change: ChangeMemory,
}

/// A page that somebody has for themselves, to make something else of it. Everybody goes on when it is dropped. Only
/// [`Writing::quiet`] makes one, and of a [`Stock`]: so whoever has one has the memory already.
#[derive(Debug)]
struct Quiet {
    alone: AlonePage,
    turn: VersionTurn,
    claim: Claim,
}

/// What became of the change that a try came to.
enum Put {
    Stored(BodyPoint, Option<VersionId>),
    /// It takes so much memory on its way to the room, and somebody who has the page alone has less.
    Needs(usize),
    /// The page is another version than the one that it was made of, and nothing was changed.
    Changed,
}

/// What became of one try with the page in hand.
enum Tried<Note> {
    Made(Replaced<Note>),
    /// The page takes more than there was for it.
    Needs(Needs),
    /// It took too long.
    Lost,
}

impl Writing<'_> {
    /// Makes something else of the page.
    pub(in crate::content) async fn replace<C: Change>(
        &self,
        expected: Expected,
        change: &C,
    ) -> Result<Replaced<C::Note>, AppError> {
        let mut claimed = change.takes();
        let mut tries = 0;
        let needs = loop {
            let read = stored::read_to_change(self.state, &self.page, claimed);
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
            let (wanted, note) = self.made(change, &current, &claim).await?;
            let needs = Needs::of(&current.blocks, claimed, &wanted.0);
            let put = self.put(C::KEPT, (current, claim), wanted, None);
            match (put.await?, expected) {
                (Put::Stored(at, kept), _) => return Ok(Replaced { at, kept, note }),
                (Put::Needs(_) | Put::Changed, Expected::Version(_)) => {
                    return Err(BODY_CHANGED.into());
                }
                (Put::Needs(_) | Put::Changed, Expected::Any) if tries == IN_PASSING => {
                    break needs;
                }
                (Put::Needs(_) | Put::Changed, Expected::Any) => {}
            }
        };
        self.replace_alone(change, needs).await
    }

    /// The same while everybody else waits, for as long as they may be made to.
    async fn replace_alone<C: Change>(
        &self,
        change: &C,
        mut needs: Needs,
    ) -> Result<Replaced<C::Note>, AppError> {
        let time = TimeAlone::default();
        for _ in IN_PASSING..TRIES {
            // Here nobody waits for this one yet.
            let stock = self.stock(needs).await?;
            let Some(quiet) = self.quiet(stock, &time).await? else {
                continue;
            };
            match self.try_alone(change, quiet, needs.more).await? {
                Tried::Made(replaced) => return Ok(replaced),
                Tried::Needs(more) => needs = needs.and(more),
                Tried::Lost => {}
            }
        }
        // It takes longer than others can be made to wait.
        Err(AppError::PageBusy)
    }

    /// One try with the page in hand, and with the memory that came before it. If that is not enough, all of it is given
    /// back, the page first of all.
    async fn try_alone<C: Change>(
        &self,
        change: &C,
        Quiet { alone, turn, claim }: Quiet,
        more: usize,
    ) -> Result<Tried<C::Note>, AppError> {
        let nothing = Needs::default();
        let read = stored::read_with(self.state, &self.page, (&claim, more));
        let current = match read.await? {
            Enough::There(current) => Arc::new(current),
            Enough::Needs(bytes) => {
                let page = bytes.saturating_sub(more);
                return Ok(Tried::Needs(Needs { page, ..nothing }));
            }
        };
        let takes = change.takes_on(&current, &claim).await?;
        if takes > more {
            let more = takes;
            return Ok(Tried::Needs(Needs { more, ..nothing }));
        }
        let (wanted, note) = self.made(change, &current, &claim).await?;
        let put = self.put(C::KEPT, (current, claim), wanted, Some((alone, turn)));
        Ok(match put.await? {
            Put::Stored(at, kept) => Tried::Made(Replaced { at, kept, note }),
            Put::Needs(change) => Tried::Needs(Needs { change, ..nothing }),
            Put::Changed => Tried::Lost,
        })
    }

    /// What the change makes of the page, and the threads that the room is held to. Those are read once for each try, after
    /// the page: what is made of the page and what the room is held to know the same threads. A thread that goes after this
    /// takes its mark off the page, which is not `current` then, and if it had none, a mark that comes back with the text is
    /// the mark of nothing.
    async fn made<C: Change>(
        &self,
        change: &C,
        current: &Arc<Content>,
        claim: &Claim,
    ) -> Result<((Wanted, KnownThreads), C::Note), AppError> {
        let known = self.threads().await?;
        let (wanted, note) = change.make(current, &known, claim).await?;
        Ok(((wanted, known), note))
    }

    /// Waits for all the memory of a try, with some to spare: the page grows until it is read.
    async fn stock(&self, needs: Needs) -> Result<Stock, AppError> {
        let Needs { page, more, change } = needs.with_some_to_spare();
        let claim = claim(self.state, whose(self.scope()), page.saturating_add(more)).await?;
        let change = self.room.memory_for(change).await;
        let change = change.map_err(|why| refused(why, Reached::Nothing))?;
        Ok(Stock { claim, change })
    }

    /// The page for this change alone. In this order: whoever has their turn waits for the room, and nobody the other way
    /// around. `None`: it was over before everything that came first was stored.
    async fn quiet(&self, stock: Stock, time: &TimeAlone) -> Result<Option<Quiet>, AppError> {
        let Stock { claim, change } = stock;
        let turn = replacing(self.state, self.page.body()).await?;
        match self.room.alone(change, time).await {
            Ok(alone) => Ok(Some(Quiet { alone, turn, claim })),
            Err(EditRefused::Changed) => Ok(None),
            Err(why) => Err(refused(why, Reached::Nothing)),
        }
    }

    /// `why`: of the version that is kept. `hand`: what somebody has who has the page alone.
    async fn put(
        &self,
        why: VersionCause,
        (current, claim): (Arc<Content>, Claim),
        (wanted, known): (Wanted, KnownThreads),
        hand: Option<(AlonePage, VersionTurn)>,
    ) -> Result<Put, AppError> {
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
        let (plan, told) = self.telling(|tell| match why {
            VersionCause::BeforeRestore => Plan::bring_back(at, blocks, known, tell),
            VersionCause::Auto | VersionCause::BeforeReplace | VersionCause::BeforeRestart => {
                Plan::replace(at, blocks, known, tell)
            }
        });
        if let Some((alone, _)) = &hand
            && !alone.covers(plan.bytes())
        {
            return Ok(Put::Needs(plan.bytes()));
        }
        let replaced = async {
            // Nobody else who replaces something finds the version of this try and rests on it, in case it is taken back.
            // The memory for the change comes before that turn.
            let (way, turn) = match hand {
                Some((alone, turn)) => (Way::Alone(alone), turn),
                None => {
                    let memory = self.room.memory_for(plan.bytes()).await;
                    let memory = memory.map_err(|why| refused(why, Reached::Nothing))?;
                    let turn = replacing(self.state, self.page.body()).await?;
                    (Way::Passing(memory), turn)
                }
            };
            let kept = match is_changed {
                true => self.keep(&turn, current, why).await?,
                false => None,
            };
            let edited = self.edit_with(way, (plan, told)).await;
            drop(claim);
            // Or there would be one for every try, and the history would tell of a change that never was.
            if let Some(kept) = kept.filter(|_| has_changed_nothing(&edited)) {
                self.take_back(&turn, kept).await;
            }
            let version = kept.map(|kept| kept.version);
            Ok(edited?.map(|at| (at, version)))
        };
        let put = self.spending(new_bytes + to_keep, replaced).await?;
        Ok(put.map_or(Put::Changed, |(at, kept)| Put::Stored(at, kept)))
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
    pub(super) async fn take_back(&self, turn: &VersionTurn, kept: Kept) {
        let forgotten = self.store.forget_revision(turn, kept).await;
        if let Err(error) = forgotten {
            let page = self.id().0;
            tracing::warn!(error = ?anyhow::Error::from(error), ?page, "a version stays that was kept for nothing");
        }
    }
}

#[cfg(test)]
#[path = "replacing_tests.rs"]
mod tests;
