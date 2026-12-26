//! What a room has in memory besides its document, and because of whom.
//!
//! A few bytes can make a room keep megabytes: the text of a note, or a page for somebody who waits for
//! it. Whatever is kept because of a browser counts here with its real size, against the account of
//! whoever sent it, and this is what every limit asks.

use zettel_api::UserId;
use zettel_doc::engine::DocEngine;

use super::Room;
use crate::batch::Unsaved;

/// What even a room with nobody in it has: the settings, and maps, which take room for eleven things when
/// they get the first one.
const SMALL_THINGS: usize = 8 << 10;

/// A note is here once, however many parts are taken out of it, and a second time while a batch writes it
/// out.
const COPIES_OF_A_NOTE: usize = 2;

impl<E: DocEngine> Room<E> {
    /// The memory that this room takes, without its document. Roughly, and rather too much than too
    /// little. The server adds this up over all rooms for its own limit.
    #[must_use]
    pub fn held(&self) -> usize {
        SMALL_THINGS
            + size_of::<Self>()
            + self.log.held()
            + self.notes.held()
            + self.put_backs.held()
            + self.peers.held()
            + self.claims.held()
            + self.presence.held()
            + self.deferred.held()
            + self.unchanged_edits.held()
            + self.work.held()
            + self.whole().map_or(0, |whole| whole.frame.len())
    }

    /// What waits because of this account: its unsaved edits, what it has sent or asked the API for while
    /// the document was away, pages that its sockets wait for, and answers to changes of nothing.
    pub(super) fn share_of(&self, account: UserId) -> Unsaved {
        let mut share = self.log.slot().unsaved_of(account);
        share.add(
            self.deferred
                .shares()
                .get(&account)
                .copied()
                .unwrap_or_default(),
        );
        share.add(Unsaved {
            rows: 0,
            bytes: self.peers.held_for(account) + self.unchanged_edits.held_for(account),
        });
        share
    }

    /// Whether so much more may wait because of this account. One thing alone may be larger than the
    /// limit, or it could never come at all.
    pub(super) fn has_room_for(&self, account: UserId, bytes: usize) -> bool {
        let share = self.share_of(account).bytes;
        share == 0 || share.saturating_add(bytes) <= self.settings.policy.share_bytes
    }

    /// The same for texts that were lost with an update of this account.
    pub(super) fn has_room_for_notes(&self, account: UserId, texts: usize, bytes: usize) -> bool {
        let policy = &self.settings.policy;
        let theirs = self.notes.of_account(account);
        let bytes = theirs
            .bytes
            .saturating_add(bytes)
            .saturating_mul(COPIES_OF_A_NOTE);
        theirs.texts + texts <= policy.most_lost_texts
            && (theirs.texts == 0 || bytes <= policy.share_bytes)
    }
}
