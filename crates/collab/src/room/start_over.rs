//! Giving a page a new document with the same content.
//!
//! A document only grows: every page view that types adds a client id, and none ever goes. And a
//! crafted update can leave one of which no snapshot can be made. Both are cured by a new document,
//! at a moment when nobody has anything unsaved.

use std::time::Instant;

use zettel_api::{AccessLevel, PageServerMessage};
use zettel_doc::engine::{
    ClientId, Config, DocEngine, Edit, EditError, Element, Fault, Node, Snapshot, SnapshotError,
    Tree,
};

use super::Room;
use super::io::{Output, StartOverReason, StartOverResult};
use crate::close::CloseReason;

/// Why there is no new document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FreshDocumentError {
    #[error(transparent)]
    Fault(#[from] Fault),
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
}

/// Makes a new document with this content: the same text, block ids and marks, and blocks that this
/// version does not know. Only what no editor can show is left out.
///
/// It takes a while for a large page.
///
/// # Errors
///
/// When the content does not make a document that can be stored.
pub fn fresh_document<E: DocEngine>(
    content: &Tree,
    client: ClientId,
    config: Config,
) -> Result<Snapshot, FreshDocumentError> {
    let mut document = E::create(client, config)?;
    let nodes = without_foreign(&content.children);
    if !nodes.is_empty() {
        document.edit(document.revision(), &Edit::ReplaceAll { nodes })?;
    }
    Ok(document.encode_snapshot()?)
}

fn without_foreign(nodes: &[Node]) -> Vec<Node> {
    let kept = nodes.iter().filter_map(|node| match node {
        Node::Element(element) => Some(Node::Element(Element {
            name: element.name.clone(),
            attributes: element.attributes.clone(),
            children: without_foreign(&element.children),
        })),
        Node::Text(_) => Some(node.clone()),
        Node::Foreign => None,
    });
    kept.collect()
}

/// Why the room takes no more edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    StartOver(StartOverReason),
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Everything as usual.
    Open,
    /// The browsers were told to stop. What is on its way is still taken.
    Grace {
        until: Instant,
        reason: StartOverReason,
    },
    /// Nothing is taken any more, and what was taken is being saved.
    Closing(Goal),
    /// The new document is being made.
    Replacing(StartOverReason),
}

#[derive(Debug)]
pub(super) struct StartingOver {
    phase: Phase,
    /// Since when it does not wait any longer for everybody to leave.
    urgent_since: Option<Instant>,
    not_before: Option<Instant>,
}

impl Default for StartingOver {
    fn default() -> Self {
        Self {
            phase: Phase::Open,
            urgent_since: None,
            not_before: None,
        }
    }
}

impl StartingOver {
    pub(super) fn is_open(&self) -> bool {
        self.phase == Phase::Open
    }

    pub(super) fn takes_updates(&self) -> bool {
        matches!(self.phase, Phase::Open | Phase::Grace { .. })
    }
}

impl<E: DocEngine> Room<E> {
    fn clients(&self) -> usize {
        match &self.body {
            super::Body::Open(document) => document.clients(),
            super::Body::Asking(..) | super::Body::Reloading(_) | super::Body::Over(_) => 0,
        }
    }

    fn needs_new_document(&self) -> Option<StartOverReason> {
        if self.settling.can_have_no_snapshot() {
            return Some(StartOverReason::NoSnapshot);
        }
        let has_many = self.clients() > self.settings.policy.many_clients;
        has_many.then_some(StartOverReason::ManyClients)
    }

    fn cannot_wait(&self) -> bool {
        let policy = &self.settings.policy;
        self.clients() >= policy.too_many_clients
            || self.settling.log_bytes() >= policy.long_log_bytes
    }

    /// When to start over with people on the page.
    fn start_over_at(&self, urgent_since: Instant) -> Instant {
        let policy = &self.settings.policy;
        let latest = urgent_since + policy.start_over_latest;
        let quiet = self.last_edit.map(|last| last + policy.start_over_quiet);
        quiet.map_or(self.now, |quiet| quiet.min(latest))
    }

    /// Goes one step further, if it is time.
    pub(super) fn advance_start_over(&mut self) {
        match self.starting_over.phase {
            Phase::Open => self.consider_start_over(),
            Phase::Grace { until, reason } if until <= self.now => {
                self.starting_over.phase = Phase::Closing(Goal::StartOver(reason));
                self.finish_closing();
            }
            Phase::Closing(_) => self.finish_closing(),
            Phase::Grace { .. } | Phase::Replacing(_) => {}
        }
    }

    fn consider_start_over(&mut self) {
        let Some(reason) = self.needs_new_document() else {
            self.starting_over.urgent_since = None;
            return;
        };
        let too_early = self
            .starting_over
            .not_before
            .is_some_and(|at| self.now < at);
        // A note is text that is on nobody's page right now. It has to be back first.
        if too_early || !self.notes.is_empty() {
            return;
        }
        if self.peers.is_empty() {
            self.starting_over.phase = Phase::Closing(Goal::StartOver(reason));
            return self.finish_closing();
        }
        if !self.cannot_wait() {
            return;
        }
        let since = *self.starting_over.urgent_since.get_or_insert(self.now);
        if self.start_over_at(since) <= self.now && self.log.is_all_stored() {
            self.begin_grace(reason);
        }
    }

    fn begin_grace(&mut self, reason: StartOverReason) {
        self.starting_over.phase = Phase::Grace {
            until: self.now + self.settings.policy.start_over_grace,
            reason,
        };
        let live = self.peers.all_live();
        let above = live.filter(|(_, _, live)| live.level > AccessLevel::View);
        for id in above.map(|(id, _, _)| id).collect::<Vec<_>>() {
            let level = AccessLevel::View;
            self.tell(id, PageServerMessage::Level { level });
        }
    }

    fn finish_closing(&mut self) {
        let Phase::Closing(goal) = self.starting_over.phase else {
            return;
        };
        if !self.log.is_all_stored() || !self.notes.is_empty() {
            return;
        }
        match goal {
            Goal::Stop => self.end(CloseReason::Stopping),
            Goal::StartOver(reason) => {
                self.starting_over.phase = Phase::Replacing(reason);
                let from = self.log.stored_point();
                self.out.push(Output::StartOver { reason, from });
            }
        }
    }

    pub(super) fn stop(&mut self) {
        self.starting_over.phase = Phase::Closing(Goal::Stop);
        self.notes.hand_over_all(self.now);
    }

    pub(super) fn started_over(&mut self, result: StartOverResult) {
        let reason = match self.starting_over.phase {
            Phase::Replacing(reason) => Some(reason),
            Phase::Open | Phase::Grace { .. } | Phase::Closing(_) => None,
        };
        match (result, reason) {
            // Whatever the room has done since: its document is not the page's any more.
            (StartOverResult::Done, _) => self.end(CloseReason::StartedOver),
            (StartOverResult::Impossible, Some(StartOverReason::NoSnapshot)) => {
                self.end(CloseReason::Unreadable);
            }
            (StartOverResult::NotNow | StartOverResult::Impossible, Some(_)) => self.go_on(),
            (StartOverResult::NotNow | StartOverResult::Impossible, None) => {}
        }
    }

    /// The page keeps its document for now, and everybody may edit again.
    fn go_on(&mut self) {
        let later = self.now + self.settings.policy.start_over_latest;
        self.starting_over = StartingOver {
            not_before: Some(later),
            ..StartingOver::default()
        };
        let live = self.peers.all_live();
        let states = live.map(|(id, _, live)| (id, live.receipts.has_missed(), live.level));
        for (id, has_missed, level) in states.collect::<Vec<_>>() {
            if has_missed {
                // It sent something that was not taken, and has to send it again.
                self.close(id, CloseReason::Restarting);
            } else if level > AccessLevel::View {
                self.tell(id, PageServerMessage::Level { level });
            }
        }
    }

    /// When [`Room::advance_start_over`] has something to do although nothing happens.
    pub(super) fn start_over_deadline(&self) -> Option<Instant> {
        match self.starting_over.phase {
            Phase::Grace { until, .. } => Some(until),
            Phase::Open => {
                let since = self.starting_over.urgent_since?;
                Some(self.start_over_at(since)).filter(|at| *at > self.now)
            }
            Phase::Closing(_) | Phase::Replacing(_) => None,
        }
    }
}
