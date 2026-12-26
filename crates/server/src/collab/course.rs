//! What the whole server is doing, as every room and the saver see it.

use tokio::sync::watch;
use zettel_api::StorageState;
use zettel_collab::CloseReason;

/// Whether anything can be saved, and whether anybody new is let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Course {
    pub(super) storage: StorageState,
    pub(super) phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Open,
    /// Rooms take nothing new, save what they have, and close.
    Stopping,
    /// Rooms close now, whatever is not saved. Its authors still have it.
    Over(CloseReason),
}

/// Where the course is set. Everybody else follows a receiver.
#[derive(Debug)]
pub(super) struct Helm(watch::Sender<Course>);

impl Default for Helm {
    fn default() -> Self {
        Self(watch::Sender::new(Course {
            storage: StorageState::Ok,
            phase: Phase::Open,
        }))
    }
}

impl Helm {
    pub(super) fn course(&self) -> Course {
        *self.0.borrow()
    }

    pub(super) fn follow(&self) -> watch::Receiver<Course> {
        self.0.subscribe()
    }

    /// Whether new saves may start.
    pub(super) fn set_storage(&self, storage: StorageState) {
        self.set(|course| course.storage = storage);
    }

    /// Lets nobody new in. It does not take back that everything is over.
    pub(super) fn stop(&self) {
        self.set(|course| {
            if course.phase == Phase::Open {
                course.phase = Phase::Stopping;
            }
        });
    }

    /// The first reason stays.
    pub(super) fn end(&self, why: CloseReason) {
        self.set(|course| {
            if !matches!(course.phase, Phase::Over(_)) {
                course.phase = Phase::Over(why);
            }
        });
    }

    fn set(&self, change: impl FnOnce(&mut Course)) {
        self.0.send_if_modified(|course| {
            let before = *course;
            change(course);
            *course != before
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_to_close_does_not_open_again() {
        let helm = Helm::default();
        helm.set_storage(StorageState::Degraded);
        helm.stop();
        assert_eq!(helm.course().phase, Phase::Stopping);
        helm.end(CloseReason::Restarting);
        helm.end(CloseReason::Stopping);
        helm.stop();
        helm.set_storage(StorageState::Ok);
        let expected = Course {
            storage: StorageState::Ok,
            phase: Phase::Over(CloseReason::Restarting),
        };
        assert_eq!(helm.course(), expected);
    }
}
