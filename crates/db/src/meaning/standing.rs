//! What models there are, which one answers where, and when the numbers of one may go. This is the only place that says it, and
//! it has no clock and no database.
//!
//! One model reads: the one that was chosen last. It reads a workspace to its end, and then it is *done* there. The rules are two:
//!
//! - **In a workspace answers** the newest model that is done there. If none is, it is the one that reads, and search says that
//!   it is not ready.
//! - **Nothing of use goes**: in a workspace stays what the one that reads has made, and what the one that answers has. All else
//!   may go, and a model that answers nowhere as well.
//!
//! **A model that cannot be opened at this start answers nowhere, and keeps what it has made** ([`Earlier::NotOpened`]): its file
//! can be there at the next one, and every page would have to be read again. Nobody knows then what its numbers are called. So
//! wherever it may have answered, nothing goes but what the models that are known have made and do not need. It is over there
//! as for any other model, once a newer one is done.
//!
//! So whoever goes back to a model that has not gone yet has it answer at once, and a third one that is chosen in the middle takes
//! nothing away from anybody.

use std::collections::{BTreeSet, HashSet};

use zettel_api::WorkspaceId;
use zettel_meaning::MadeBy;

/// A model that was chosen before the one that reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Earlier {
    Known(MadeBy),
    /// The one that comes with the server, which could not be opened at this start.
    NotOpened,
}

/// What may go in a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goes {
    /// All that none of these has made.
    AllBut(Vec<MadeBy>),
    /// What these have made, and nothing else: there can be numbers of use of which nobody knows who has made them.
    Only(Vec<MadeBy>),
}

impl Goes {
    /// The same, but what these have made stays.
    #[must_use]
    pub fn sparing(self, stay: &[MadeBy]) -> Self {
        match self {
            Self::AllBut(mut kept) => {
                kept.extend(stay);
                Self::AllBut(kept)
            }
            Self::Only(mut gone) => {
                gone.retain(|it| !stay.contains(it));
                Self::Only(gone)
            }
        }
    }
}

/// How the models stand to each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    /// The newest first. The first one reads, and there is always one.
    now: MadeBy,
    earlier: Vec<Earlier>,
    done: HashSet<(WorkspaceId, MadeBy)>,
}

impl Standing {
    /// `earlier` has the newest first. What is done by others counts for nothing.
    #[must_use]
    pub fn new(
        now: MadeBy,
        earlier: Vec<Earlier>,
        done: impl IntoIterator<Item = (WorkspaceId, MadeBy)>,
    ) -> Self {
        let before = earlier.into_iter();
        let earlier: Vec<Earlier> = before.filter(|it| *it != Earlier::Known(now)).collect();
        let is_known = |model| model == now || earlier.contains(&Earlier::Known(model));
        Self {
            done: done.into_iter().filter(|(_, it)| is_known(*it)).collect(),
            now,
            earlier,
        }
    }

    /// The one that reads the pages.
    #[must_use]
    pub fn now(&self) -> MadeBy {
        self.now
    }

    /// The one that answers in a workspace.
    #[must_use]
    pub fn answering(&self, workspace: WorkspaceId) -> MadeBy {
        let mut models = self.known();
        let done = models.find(|model| self.done.contains(&(workspace, *model)));
        done.unwrap_or(self.now)
    }

    /// Whether the one that reads has read this workspace to its end.
    #[must_use]
    pub fn is_done(&self, workspace: WorkspaceId) -> bool {
        self.done.contains(&(workspace, self.now))
    }

    /// The one that reads has read all of this workspace, and answers there from now on.
    pub fn finish(&mut self, workspace: WorkspaceId) {
        self.done.insert((workspace, self.now));
    }

    /// Every model whose numbers have a name here, the newest first.
    fn known(&self) -> impl Iterator<Item = MadeBy> {
        let earlier = self.earlier.iter().filter_map(|it| match it {
            Earlier::Known(model) => Some(*model),
            Earlier::NotOpened => None,
        });
        std::iter::once(self.now).chain(earlier)
    }

    /// Whether the model that could not be opened may be the one that would answer here: no newer one is done.
    fn may_need_the_one_not_opened(&self, workspace: WorkspaceId) -> bool {
        let is_done = |model| self.done.contains(&(workspace, model));
        let mut newer = self
            .earlier
            .iter()
            .take_while(|it| !matches!(it, Earlier::NotOpened));
        self.earlier.contains(&Earlier::NotOpened)
            && !is_done(self.now)
            && !newer.any(|it| matches!(it, Earlier::Known(model) if is_done(*model)))
    }

    /// What may go in a workspace.
    #[must_use]
    pub fn goes_in(&self, workspace: WorkspaceId) -> Goes {
        let stay = [self.now, self.answering(workspace)];
        if self.may_need_the_one_not_opened(workspace) {
            return Goes::Only(self.known().collect()).sparing(&stay);
        }
        Goes::AllBut(stay.to_vec())
    }

    /// The earlier ones that no workspace needs, of these, which are all that there are.
    #[must_use]
    pub fn of_no_use(&self, workspaces: &[WorkspaceId]) -> Vec<Earlier> {
        let answering: BTreeSet<[u8; 16]> = workspaces
            .iter()
            .map(|workspace| self.answering(*workspace).to_stored())
            .collect();
        let is_of_no_use = |it: &Earlier| match it {
            Earlier::Known(model) => !answering.contains(&model.to_stored()),
            Earlier::NotOpened => !workspaces
                .iter()
                .any(|workspace| self.may_need_the_one_not_opened(*workspace)),
        };
        let earlier = self.earlier.iter().copied();
        earlier.filter(is_of_no_use).collect()
    }
}
