//! Which model reads the pages at the moment, and which one answers for each workspace.
//!
//! When an admin of the server chooses another model, every page has to be read anew. **Until the new one has read all of a
//! workspace, the one before answers there, alone**: nothing is ever compared with the numbers of two models. What it knows is
//! of the pages as they were, so search says meanwhile that it is not ready yet. When nothing is left to read in a workspace,
//! the new one answers there and what the one before has made is taken away ([`Readers::take_over`]).
//!
//! Which workspaces are done is not stored: they are those without numbers of the model before. So a server that was killed in
//! the middle goes on where it was.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;
use zettel_api::WorkspaceId;
use zettel_meaning::MadeBy;

use super::NotUnderstood;
use super::reader::Reader;

/// The model before, and where it still answers.
#[derive(Debug)]
pub(super) struct Before {
    pub(super) reader: Reader,
    pub(super) answers_in: HashSet<WorkspaceId>,
}

#[derive(Debug, Default)]
pub(super) enum State {
    /// Nobody knows yet, or the model is being opened.
    #[default]
    Beginning,
    /// There is no model, and the log says why.
    Off,
    Reads {
        now: Reader,
        before: Option<Before>,
    },
}

/// Who answers a question.
#[derive(Debug, Clone)]
pub(super) struct Answering {
    pub(super) reader: Reader,
    /// Another one is reading everything anew, and this one knows the pages as they were.
    pub(super) is_before: bool,
}

/// What came of it that a workspace was read to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TakenOver {
    pub(super) from: MadeBy,
    /// The one before answers nowhere any more.
    pub(super) was_last: bool,
}

#[derive(Debug, Default)]
pub(super) struct Readers {
    state: Mutex<State>,
    /// Another one was chosen, or the one before is not needed any more.
    pub(super) again: Notify,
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
        match &*self.state() {
            State::Reads { now, .. } => Some(now.clone()),
            State::Beginning | State::Off => None,
        }
    }

    pub(super) fn answering(&self, workspace: WorkspaceId) -> Result<Answering, NotUnderstood> {
        let state = self.state();
        let State::Reads { now, before } = &*state else {
            return Err(NotUnderstood::NotReady);
        };
        let before = before.as_ref();
        let before = before.filter(|before| before.answers_in.contains(&workspace));
        Ok(Answering {
            reader: before.map_or(now, |before| &before.reader).clone(),
            is_before: before.is_some(),
        })
    }

    /// Whether the one before still answers in this workspace.
    pub(super) fn is_exchanging(&self, workspace: WorkspaceId) -> bool {
        self.answering(workspace).is_ok_and(|it| it.is_before)
    }

    /// From now on the new one answers there. `None` if it does already.
    pub(super) fn take_over(&self, workspace: WorkspaceId) -> Option<TakenOver> {
        let mut state = self.state();
        let State::Reads {
            before: Some(before),
            ..
        } = &mut *state
        else {
            return None;
        };
        let was_there = before.answers_in.remove(&workspace);
        was_there.then(|| TakenOver {
            from: before.reader.made_by(),
            was_last: before.answers_in.is_empty(),
        })
    }

    /// Forgets the workspaces that are not among these, which were deleted. Says whether the one before answers nowhere any more
    /// because of that.
    pub(super) fn only_in(&self, workspaces: &[WorkspaceId]) -> bool {
        let mut state = self.state();
        let State::Reads {
            before: Some(before),
            ..
        } = &mut *state
        else {
            return false;
        };
        let was_empty = before.answers_in.is_empty();
        before.answers_in.retain(|it| workspaces.contains(it));
        before.answers_in.is_empty() && !was_empty
    }
}
