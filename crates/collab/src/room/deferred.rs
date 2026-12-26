//! What came while the document was away.

use std::collections::{BTreeMap, VecDeque};

use bytes::Bytes;
use zettel_api::UserId;
use zettel_doc::engine::DocEngine;

use super::Room;
use super::io::{EditRefused, Entering, Have, Input};
use super::peers::Peer;
use crate::batch::Unsaved;
use crate::close::CloseReason;

/// Inputs that are handled when the document is there again, in their order.
#[derive(Debug, Default)]
pub(crate) struct Deferred {
    inputs: VecDeque<(Input, Option<UserId>, Unsaved)>,
    /// What of it is from each account.
    shares: BTreeMap<UserId, Unsaved>,
    held: Unsaved,
}

impl Deferred {
    /// `account` is whose it is, if it is anybody's.
    pub(crate) fn push(&mut self, input: Input, account: Option<UserId>) {
        // A frame can be a small part of the buffer that it was read into, which it would keep.
        let input = if let Input::Frame { peer, frame } = &input {
            Input::Frame {
                peer: *peer,
                frame: Bytes::copy_from_slice(frame),
            }
        } else {
            input
        };
        let size = Unsaved::of_one(bytes_of(&input));
        self.held.add(size);
        if let Some(account) = account {
            self.shares.entry(account).or_default().add(size);
        }
        self.inputs.push_back((input, account, size));
    }

    pub(crate) fn pop(&mut self) -> Option<Input> {
        self.take(0)
    }

    /// The end of a save. Whoever waits for that needs it before everything else.
    pub(crate) fn pop_saved(&mut self) -> Option<Input> {
        let mut inputs = self.inputs.iter();
        self.take(inputs.position(|(input, ..)| matches!(input, Input::Saved(_)))?)
    }

    fn take(&mut self, index: usize) -> Option<Input> {
        let (input, account, size) = self.inputs.remove(index)?;
        if self.inputs.is_empty() {
            // It would keep the room for all that were in it.
            self.inputs = VecDeque::new();
        }
        self.held.take(size);
        if let Some(account) = account
            && let Some(share) = self.shares.get_mut(&account)
        {
            share.take(size);
            if *share == Unsaved::default() {
                self.shares.remove(&account);
            }
        }
        Some(input)
    }

    pub(crate) fn shares(&self) -> &BTreeMap<UserId, Unsaved> {
        &self.shares
    }

    /// The memory that all of it takes.
    pub(crate) fn held(&self) -> usize {
        self.held.bytes + self.inputs.capacity() * size_of::<(Input, Option<UserId>, Unsaved)>()
    }
}

impl<E: DocEngine> Room<E> {
    /// Keeps an input until the document is there again.
    pub(super) fn defer(&mut self, input: Input) {
        let account = self.sender_of(&input);
        if let (Input::Frame { peer, frame }, Some(account)) = (&input, account)
            && !self.has_room_for(account, frame.len())
        {
            // Nothing of it was confirmed, so it comes again.
            return self.close(*peer, CloseReason::Busy);
        }
        if let Input::Edit {
            plan,
            author,
            ticket,
        } = &input
            && !self.has_room_for(*author, plan.bytes)
        {
            return self.answer(*ticket, Err(EditRefused::Busy));
        }
        self.deferred.push(input, account);
    }

    fn sender_of(&self, input: &Input) -> Option<UserId> {
        if let Input::Reserve(reserve) = input {
            return Some(reserve.person.user_id);
        }
        if let Input::Edit { author, .. } = input {
            return Some(*author);
        }
        let (Input::Frame { peer, .. } | Input::Enter(Entering { peer, .. })) = input else {
            return None;
        };
        self.peers.get(*peer).map(Peer::account)
    }

    pub(super) fn next_deferred(&mut self) -> Option<Input> {
        if !self.is_waiting() {
            return self.deferred.pop();
        }
        // It may have come before anybody knew that the document waits for it.
        self.awaits_batch
            .then(|| self.deferred.pop_saved())
            .flatten()
    }
}

/// What it has besides itself.
fn bytes_of(input: &Input) -> usize {
    match input {
        Input::Frame { frame, .. } => frame.len(),
        Input::Enter(entering) => match &entering.have {
            Have::Document { state_vector, .. } => state_vector.as_bytes().len(),
            Have::Through(_) => 0,
        },
        Input::Reserve(reserve) => reserve.person.name.as_str().len(),
        // It keeps the batch. Mostly the save slot has it as well, but not when it has counted as lost and
        // another outcome of it came first.
        Input::Saved(outcome) => outcome.batch.held(),
        Input::Edit { plan, .. } => plan.bytes,
        Input::Level { .. }
        | Input::Leave(_)
        | Input::Allow { .. }
        | Input::Reloaded { .. }
        | Input::Settled(..)
        | Input::StartedOver(_)
        | Input::Storage(_)
        | Input::Deadline
        | Input::Stop
        | Input::End(_) => 0,
    }
}
