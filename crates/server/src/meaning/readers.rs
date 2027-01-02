//! Which model reads the pages at the moment, and which one answers for each workspace.
//!
//! When an admin of the server chooses another model, every page has to be read anew. **Until the new one has read all of a
//! workspace, one from before answers there, alone**: nothing is ever compared with the numbers of two models. What that one
//! knows is of the pages as they were, so search says meanwhile that it is not ready yet.
//!
//! The rules are in [`Standing`] and nowhere else. Here are only the models that it speaks of. All that it knows is stored, so a
//! server that was killed in the middle goes on where it was.

use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;
use zettel_api::WorkspaceId;
use zettel_db::meaning::{Earlier, Goes, Standing};
use zettel_meaning::MadeBy;

use super::NotUnderstood;
use super::reader::Reader;

#[derive(Debug, Default)]
pub(super) enum State {
    /// Nobody knows yet, or the model is being opened.
    #[default]
    Beginning,
    /// There is no model, and the log says why.
    Off,
    Reads {
        standing: Standing,
        /// Each that `standing` speaks of.
        readers: Vec<Reader>,
    },
}

impl State {
    fn reader(&self, of: impl FnOnce(&Standing) -> MadeBy) -> Option<Reader> {
        match self {
            Self::Beginning | Self::Off => None,
            Self::Reads { standing, readers } => {
                let model = of(standing);
                readers.iter().find(|it| it.made_by() == model).cloned()
            }
        }
    }

    fn standing(&mut self) -> Option<&mut Standing> {
        match self {
            Self::Beginning | Self::Off => None,
            Self::Reads { standing, .. } => Some(standing),
        }
    }
}

/// Who answers a question.
#[derive(Debug, Clone)]
pub(super) struct Answering {
    pub(super) reader: Reader,
    /// Another one is reading everything anew, and this one knows the pages as they were.
    pub(super) is_before: bool,
}

#[derive(Debug, Default)]
pub(super) struct Readers {
    state: Mutex<State>,
    /// Another one was chosen, or one from before is not needed any more.
    pub(super) again: Notify,
    /// There can be numbers that nobody needs any more.
    pub(super) tidy: Notify,
}

impl Readers {
    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn set(&self, state: State) {
        *self.state() = state;
    }

    pub(super) fn is_off(&self) -> bool {
        matches!(*self.state(), State::Off)
    }

    /// The one that reads pages.
    pub(super) fn now(&self) -> Option<Reader> {
        self.state().reader(Standing::now)
    }

    pub(super) fn answering(&self, workspace: WorkspaceId) -> Result<Answering, NotUnderstood> {
        let mut state = self.state();
        let reader = state.reader(|standing| standing.answering(workspace));
        let reader = reader.ok_or(NotUnderstood::NotReady)?;
        let now = state.standing().map(|standing| standing.now());
        Ok(Answering {
            is_before: now != Some(reader.made_by()),
            reader,
        })
    }

    /// The one that comes with the server, if it reads or answers.
    pub(super) fn built_in(&self) -> Option<MadeBy> {
        match &*self.state() {
            State::Beginning | State::Off => None,
            State::Reads { readers, .. } => readers.iter().find_map(|it| match it {
                Reader::Here(_) => Some(it.made_by()),
                Reader::Theirs(_) => None,
            }),
        }
    }

    /// Whether the one that reads has read this workspace to its end.
    pub(super) fn is_done(&self, workspace: WorkspaceId) -> bool {
        let mut state = self.state();
        state.standing().is_some_and(|it| it.is_done(workspace))
    }

    /// The one that reads has read all of this workspace. Call it once that is stored.
    pub(super) fn finish(&self, workspace: WorkspaceId) {
        if let Some(standing) = self.state().standing() {
            standing.finish(workspace);
        }
        self.tidy.notify_one();
    }

    /// What may go in a workspace. `None`: nobody knows now, so nothing does.
    pub(super) fn goes_in(&self, workspace: WorkspaceId) -> Option<Goes> {
        let mut state = self.state();
        let standing = state.standing();
        standing.map(|it| it.goes_in(workspace))
    }

    /// Those from before that none of these workspaces needs, which are all that there are.
    pub(super) fn of_no_use(&self, workspaces: &[WorkspaceId]) -> Vec<Earlier> {
        let mut state = self.state();
        let standing = state.standing();
        standing.map_or_else(Vec::new, |it| it.of_no_use(workspaces))
    }
}
