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
//! So whoever goes back to a model that has not gone yet has it answer at once, and a third one that is chosen in the middle takes
//! nothing away from anybody.

use std::collections::{BTreeSet, HashSet};

use zettel_api::WorkspaceId;
use zettel_meaning::MadeBy;

/// How the models stand to each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    /// The newest first. The first one reads, and there is always one.
    now: MadeBy,
    earlier: Vec<MadeBy>,
    done: HashSet<(WorkspaceId, MadeBy)>,
}

impl Standing {
    /// `earlier` has the newest first. What is done by others counts for nothing.
    #[must_use]
    pub fn new(
        now: MadeBy,
        earlier: Vec<MadeBy>,
        done: impl IntoIterator<Item = (WorkspaceId, MadeBy)>,
    ) -> Self {
        let earlier: Vec<MadeBy> = earlier.into_iter().filter(|it| *it != now).collect();
        let is_known = |model: MadeBy| model == now || earlier.contains(&model);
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
        let mut models = std::iter::once(self.now).chain(self.earlier.iter().copied());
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

    /// Whose numbers stay in a workspace.
    #[must_use]
    pub fn kept_in(&self, workspace: WorkspaceId) -> [MadeBy; 2] {
        [self.now, self.answering(workspace)]
    }

    /// The earlier ones that answer in none of these workspaces, which are all that there are.
    #[must_use]
    pub fn of_no_use(&self, workspaces: &[WorkspaceId]) -> Vec<MadeBy> {
        let answering: BTreeSet<[u8; 16]> = workspaces
            .iter()
            .map(|workspace| self.answering(*workspace).to_stored())
            .collect();
        let earlier = self.earlier.iter().copied();
        earlier
            .filter(|model| !answering.contains(&model.to_stored()))
            .collect()
    }
}
